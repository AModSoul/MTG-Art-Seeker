//! Commands for themed decks: boards of art picked for a deck reskinned as
//! something else (`mtg_art_core::themed`).
//!
//! A board on disk is the one truth: each command reads it, changes it and
//! saves it, holding `Themed::changing` meanwhile, and answers with what
//! changed. The user may be typing in the main window while an image they
//! saved in the finder window lands.

use mtg_art_core::{
    card_anvil::CardAnvilSend,
    manual::{self, PageCandidate, PageImage},
    settings::{ScryfallImage, Settings},
    themed::{
        board::{self, default_boards_dir, Board, BoardRow, BoardSummary, Boards, RowEdit},
        save::{credit, discard, save_pick, PickedArt},
        search::{search_url, ThemedSite},
        wishlist::{self, Theme},
        ThemedEvent,
    },
};
use tauri::{ipc::Channel, AppHandle, Manager, State};
use tauri_plugin_opener::OpenerExt;

use crate::{attention, finder, lock, send_files, AppState, Choices, CommandResult, Looking};

/// The boards, and the lock held while one is changed.
pub struct Themed {
    boards: Boards,
    changing: tokio::sync::Mutex<()>,
}

impl Themed {
    pub fn open(app: &AppHandle) -> Option<Self> {
        let dir = default_boards_dir().or_else(|| app.path().app_config_dir().ok().map(|dir| dir.join("themed")))?;
        Some(Self {
            boards: Boards::new(dir),
            changing: tokio::sync::Mutex::new(()),
        })
    }

    /// Changes the row `at` of board `id`, and answers with it as it then is.
    async fn change_row(&self, at: &RowAt, change: impl FnOnce(&mut BoardRow)) -> CommandResult<BoardRow> {
        let _changing = self.changing.lock().await;
        let mut board = self.load(&at.board)?;
        let row = row_mut(&mut board, at)?;
        change(row);
        let row = row.clone();
        self.save(&board)?;
        Ok(row)
    }

    fn load(&self, id: &str) -> CommandResult<Board> {
        self.boards.load(id).map_err(|e| format!("Couldn't read the deck: {e}"))
    }

    fn save(&self, board: &Board) -> CommandResult<()> {
        self.boards
            .save(board)
            .map_err(|e| format!("Couldn't save the deck: {e}"))
    }
}

/// A row of a board, by its place in it: rows are never moved or removed.
#[derive(Debug, Clone)]
pub struct RowAt {
    board: String,
    row: u32,
}

fn row_mut<'a>(board: &'a mut Board, at: &RowAt) -> CommandResult<&'a mut BoardRow> {
    board
        .rows
        .get_mut(at.row as usize)
        .ok_or_else(|| "That card isn't in the deck any more.".to_owned())
}

/// The row the finder window is looking for art for.
#[derive(Clone)]
pub struct ThemedSearch {
    at: RowAt,
    /// What the art is for, as the user knows it: its nickname, or the card.
    name: String,
    settings: Settings,
    events: Channel<ThemedEvent>,
}

fn report(app: &AppHandle, search: &ThemedSearch, event: ThemedEvent) {
    let (kind, text) = match &event {
        ThemedEvent::Fetching { page: true, .. } => ("loading", "Downloading the images on this page…".to_owned()),
        ThemedEvent::Fetching { page: false, .. } => ("loading", "Saving the image…".to_owned()),
        ThemedEvent::Saved { saved, .. } => (
            "success",
            match saved.pick.as_ref().and_then(|pick| pick.size) {
                Some(size) => format!("Saved art for {}: {} × {}", search.name, size.width, size.height),
                None => format!("Saved art for {}", search.name),
            },
        ),
        ThemedEvent::Choose { name, .. } => ("info", format!("Choose the art for {name} in MTG Art Seeker.")),
        ThemedEvent::NoImages => ("warning", "No image on this page is large enough.".to_owned()),
        ThemedEvent::Failed { message } => ("error", format!("Couldn't save that image: {message}")),
    };
    finder::toast(app, kind, &text);
    if matches!(event, ThemedEvent::Choose { .. }) {
        attention(app);
    }
    let _ = search.events.send(event);
}

/// Saves the image the user picked in the finder window for the row it's
/// looking for. The download is deleted either way.
pub async fn on_saved(app: &AppHandle, search: &ThemedSearch, saved: &finder::Saved) {
    report(
        app,
        search,
        ThemedEvent::Fetching {
            name: search.name.clone(),
            page: false,
        },
    );
    let event = match save(app, search, saved).await {
        Ok(event) => event,
        Err(message) => ThemedEvent::Failed { message },
    };
    let _ = std::fs::remove_file(&saved.path);
    report(app, search, event);
}

async fn save(app: &AppHandle, search: &ThemedSearch, saved: &finder::Saved) -> CommandResult<ThemedEvent> {
    let themed = &app.state::<AppState>().themed;
    let _changing = themed.changing.lock().await;
    let mut board = themed.load(&search.at.board)?;
    let row = row_mut(&mut board, &search.at)?.clone();
    let pick = save_pick(
        &search.settings,
        &board,
        &row,
        &saved.path,
        saved.image_url.as_str(),
        saved.page.as_ref().map(tauri::Url::as_str),
    )
    .await
    .map_err(|e| e.to_string())?;
    show(app, &pick);
    let old = row.pick;
    let row = row_mut(&mut board, &search.at)?;
    row.choose(pick.clone());
    let saved = Box::new(row.clone());
    let changed = themed.save(&board);
    // The board on disk names one of the two files, and the other goes.
    if changed.is_err() {
        discard(&pick, old.as_ref()).await;
    } else if let Some(old) = &old {
        discard(old, Some(&pick)).await;
    }
    changed?;
    Ok(ThemedEvent::Saved {
        board: board.id,
        row: search.at.row,
        saved,
    })
}

/// Lets the main window show a picked image, which may be in a folder the
/// settings no longer name.
fn show(app: &AppHandle, pick: &PickedArt) {
    let _ = app.asset_protocol_scope().allow_file(&pick.path);
}

/// Downloads the images of the page the user is on, for them to choose from.
pub async fn on_page(app: &AppHandle, search: &ThemedSearch, images: &[PageImage], page: Option<tauri::Url>) {
    report(
        app,
        search,
        ThemedEvent::Fetching {
            name: search.name.clone(),
            page: true,
        },
    );
    let event = match fetch_page(app, search, images, page).await {
        Ok(event) => event,
        Err(message) => ThemedEvent::Failed { message },
    };
    report(app, search, event);
}

async fn fetch_page(
    app: &AppHandle,
    search: &ThemedSearch,
    images: &[PageImage],
    page: Option<tauri::Url>,
) -> CommandResult<ThemedEvent> {
    let state = app.state::<AppState>();
    let dir = finder::page_images_dir(app).map_err(|e| e.to_string())?;
    let referer = page.as_ref().map(tauri::Url::as_str);
    // Not checked against the card's own art, which it isn't meant to be.
    let images: Vec<PageCandidate> = manual::fetch_page_images(&state.http, None, images, referer, &dir)
        .await
        .map_err(|e| e.to_string())?;
    if images.is_empty() {
        return Ok(ThemedEvent::NoImages);
    }
    let shown = images.iter().map(Into::into).collect();
    let token = Choices::offer(&state, Looking::Themed(search.clone()), page, images);
    Ok(ThemedEvent::Choose {
        token,
        name: search.name.clone(),
        images: shown,
    })
}

// --- Commands -----------------------------------------------------------------

/// The themed decks the user has, the last changed first.
#[tauri::command]
pub fn list_boards(state: State<AppState>) -> Vec<BoardSummary> {
    state.themed.boards.list()
}

/// Starts a themed deck from a wish list: a spreadsheet's cells, JSON, or a
/// card list. `title` and `theme`, where the user gave them, come before
/// the list's own; `file_name`, of the file it was read from, is its title if
/// nothing else is.
#[tauri::command]
pub async fn create_board(
    state: State<'_, AppState>,
    text: String,
    title: String,
    file_name: String,
    theme: Theme,
    settings: Settings,
) -> CommandResult<Board> {
    let mut list = wishlist::read(&text).map_err(|e| e.to_string())?;
    list.title = [title, list.title, file_name]
        .iter()
        .map(|title| title.trim())
        .find(|title| !title.is_empty())
        .unwrap_or_default()
        .to_owned();
    if !theme.search_words().is_empty() {
        list.theme = theme;
    }
    let cards = state.cards.current();
    let board = board::build(&state.http, cards.as_deref(), &settings, list)
        .await
        .map_err(|e| format!("Couldn't look the cards up: {e}"))?;
    state.themed.save(&board)?;
    Ok(board)
}

#[tauri::command]
pub fn open_board(app: AppHandle, state: State<AppState>, id: String) -> CommandResult<Board> {
    let board = state.themed.load(&id)?;
    for pick in board.rows.iter().filter_map(|row| row.pick.as_ref()) {
        show(&app, pick);
    }
    Ok(board)
}

/// Forgets a themed deck. The art saved for it stays where it is.
#[tauri::command]
pub async fn delete_board(state: State<'_, AppState>, id: String) -> CommandResult<()> {
    let _changing = state.themed.changing.lock().await;
    state.themed.boards.delete(&id).map_err(|e| e.to_string())
}

/// Changes what a row is looking for.
#[tauri::command]
pub async fn edit_board_row(
    state: State<'_, AppState>,
    board: String,
    row: u32,
    edit: RowEdit,
) -> CommandResult<BoardRow> {
    state
        .themed
        .change_row(&RowAt { board, row }, |row| row.apply(edit))
        .await
}

/// Credits a row's art to `artist`, and renames its file to match.
#[tauri::command]
pub async fn credit_board_row(
    app: AppHandle,
    state: State<'_, AppState>,
    board: String,
    row: u32,
    artist: String,
    settings: Settings,
) -> CommandResult<BoardRow> {
    let at = RowAt { board, row };
    let _changing = state.themed.changing.lock().await;
    let mut board = state.themed.load(&at.board)?;
    let row = row_mut(&mut board, &at)?;
    let pick = credit(&settings, row, &artist).await.map_err(|e| e.to_string())?;
    show(&app, &pick);
    let path = pick.path.clone();
    let old = row.pick.replace(pick);
    let row = row.clone();
    if let Err(message) = state.themed.save(&board) {
        // The board on disk still has the file's old name.
        if let Some(old) = old.filter(|old| old.path != path) {
            let _ = std::fs::rename(path, old.path);
        }
        return Err(message);
    }
    Ok(row)
}

/// Opens `site`, in the finder window, searching for `wish` to be the art of a
/// row. What becomes of each image the user saves there arrives on `on_event`.
///
/// Async because it may make the window: from a command that isn't, that stops
/// the app for good on Windows.
#[tauri::command]
#[allow(clippy::too_many_arguments)]
pub async fn find_themed_art(
    app: AppHandle,
    state: State<'_, AppState>,
    board: String,
    row: u32,
    wish: String,
    site: ThemedSite,
    settings: Settings,
    on_event: Channel<ThemedEvent>,
) -> CommandResult<()> {
    let at = RowAt { board, row };
    let mut board = state.themed.load(&at.board)?;
    let row = row_mut(&mut board, &at)?;
    let name = match row.nickname.as_str() {
        "" => row.name.clone(),
        nickname => nickname.to_owned(),
    };
    let url = search_url(site, &wish, &board.theme).ok_or("Say what to look for first.")?;
    let title = format!("Find art for {name} on {}", site.name());
    *lock(&state.search) = Some(Looking::Themed(ThemedSearch {
        at,
        name,
        settings,
        events: on_event,
    }));
    finder::open(&app, url, &title, crate::on_saved, crate::on_page).map_err(|e| e.to_string())?;
    Ok(())
}

/// Opens, in the system's browser, the page a row's art was saved from.
#[tauri::command]
pub fn open_board_page(app: AppHandle, state: State<AppState>, board: String, row: u32) -> CommandResult<()> {
    let at = RowAt { board, row };
    let mut board = state.themed.load(&at.board)?;
    let page = row_mut(&mut board, &at)?
        .pick
        .as_ref()
        .and_then(|pick| pick.page.clone())
        .ok_or("There's no page for that image.")?;
    app.opener().open_url(page, None::<&str>).map_err(|e| e.to_string())
}

/// Who made each picture picked for a themed deck, and where it's from.
#[tauri::command]
pub async fn board_credits(state: State<'_, AppState>, id: String) -> CommandResult<String> {
    let _changing = state.themed.changing.lock().await;
    Ok(state.themed.load(&id)?.credits())
}

/// Sends the art picked for a themed deck to Card Anvil, as
/// `send_to_card_anvil` sends a run's.
#[tauri::command]
pub async fn send_board_to_card_anvil(
    state: State<'_, AppState>,
    id: String,
    settings: Settings,
) -> CommandResult<CardAnvilSend> {
    let sending = state.card_anvil_sending.lock().await;
    let board = {
        let _changing = state.themed.changing.lock().await;
        state.themed.load(&id)?
    };
    let files = board.saved_files();
    if files.is_empty() {
        return Err("No art has been picked for this deck yet.".into());
    }
    send_files(
        &state,
        &sending,
        &files,
        ScryfallImage::ArtCrop,
        Some(&board.title),
        settings.card_anvil_path,
    )
    .await
}
