//! Commands for themed decks: boards of art picked for a deck reskinned as
//! something else (`mtg_art_core::themed`).
//!
//! A board on disk is the one truth: each command reads it, changes it and
//! saves it, holding `Themed::changing` meanwhile, and answers with what
//! changed. The user may be typing in the main window while an image they
//! saved in the finder window lands.

use std::{
    collections::{HashMap, HashSet},
    path::Path,
    sync::Mutex,
};

use mtg_art_core::{
    card_anvil::CardAnvilSend,
    manual::{self, PageCandidate, PageImage},
    settings::{ScryfallImage, Settings},
    themed::{
        board::{self, default_boards_dir, Board, BoardEdit, BoardRow, BoardSummary, Boards, RowEdit},
        find::{self, Candidate, Finder, FoundArt, FullArt, Rest, RowArt, SearchEvent},
        save::{credit, discard, save_pick, PickedArt},
        search::{search_url, ThemedSite},
        wishlist::{self, Theme},
        ThemedEvent,
    },
};
use tauri::{ipc::Channel, AppHandle, Manager, State};
use tauri_plugin_opener::OpenerExt;
use tokio_util::sync::CancellationToken;

use crate::{attention, finder, lock, send_files, AppState, Choices, CommandResult, Looking};

/// The boards, and the lock held while one is changed.
pub struct Themed {
    boards: Boards,
    changing: tokio::sync::Mutex<()>,
    /// The pictures found for each board's rows, by the board's id and the row's
    /// place in it. Only for as long as the app runs.
    found: Mutex<HashMap<String, HashMap<u32, RowFound>>>,
    /// The search for a whole board's art, when there's been one.
    searching: Mutex<DeckSearch>,
}

const NOT_KEPT: &str = "That picture isn't kept any more. Search again.";

/// The pictures found for a row, and what's left to find.
#[derive(Default)]
struct RowFound {
    art: Vec<Candidate>,
    rest: Rest,
}

/// The last search for a whole board's art.
#[derive(Default)]
struct DeckSearch {
    board: String,
    cancel: CancellationToken,
    /// The rows the user has looked for by hand since it began, whose pictures it
    /// leaves alone.
    by_hand: HashSet<u32>,
}

impl Themed {
    pub fn open(app: &AppHandle) -> Option<Self> {
        let dir = default_boards_dir().or_else(|| app.path().app_config_dir().ok().map(|dir| dir.join("themed")))?;
        Some(Self {
            boards: Boards::new(dir),
            changing: tokio::sync::Mutex::new(()),
            found: Mutex::default(),
            searching: Mutex::default(),
        })
    }

    /// Keeps what was found for a row, in place of what was before, and says how
    /// the board shows it.
    fn keep_found(&self, at: RowAt, art: Vec<Candidate>) -> Vec<FoundArt> {
        let shown = art.iter().map(FoundArt::from).collect();
        let found = RowFound {
            art,
            rest: Rest::default(),
        };
        lock(&self.found).entry(at.board).or_default().insert(at.row, found);
        shown
    }

    /// The pictures found for a row so far, and what's left to find: which is
    /// taken, until [`Self::keep_more`].
    fn found_so_far(&self, at: &RowAt) -> (Vec<Candidate>, Rest) {
        lock(&self.found)
            .get_mut(&at.board)
            .and_then(|rows| rows.get_mut(&at.row))
            .map(|found| (found.art.clone(), std::mem::take(&mut found.rest)))
            .unwrap_or_default()
    }

    /// Keeps `more` as well as what was found for a row, which was `shown`. Says how
    /// the board shows them all, and where the new ones begin.
    fn keep_more(&self, at: &RowAt, shown: &[Candidate], more: Vec<Candidate>, rest: Rest) -> (Vec<FoundArt>, usize) {
        let mut found = lock(&self.found);
        // Its deck may have been deleted.
        let Some(found) = found.get_mut(&at.board).and_then(|rows| rows.get_mut(&at.row)) else {
            return (Vec::new(), 0);
        };
        let from = found.art.len();
        find::add(&mut found.art, more);
        // Another search may have put others in their place, and those that were
        // there are to be found again.
        if found.art.first().map(|art| art.id) == shown.first().map(|art| art.id) {
            found.rest = rest;
        }
        (found.art.iter().map(FoundArt::from).collect(), from)
    }

    /// Notes that the user is looking for the row `at` by hand.
    fn look_by_hand(&self, at: &RowAt) {
        let mut searching = lock(&self.searching);
        if searching.board == at.board {
            searching.by_hand.insert(at.row);
        }
    }

    /// Whether the user has looked for the row `at` by hand since the search for
    /// its board began.
    fn is_by_hand(&self, at: &RowAt) -> bool {
        let searching = lock(&self.searching);
        searching.board == at.board && searching.by_hand.contains(&at.row)
    }

    /// The row `at` as it now is, if the search for its board should look for it.
    fn wanting(&self, at: &RowAt) -> Option<BoardRow> {
        if self.is_by_hand(at) {
            return None;
        }
        let mut board = self.load(&at.board).ok()?;
        let row = row_mut(&mut board, at).ok()?;
        row.is_wanting().then(|| row.clone())
    }

    /// The picture named `id` that was found for a row.
    fn found(&self, at: &RowAt, id: u32) -> CommandResult<Candidate> {
        lock(&self.found)
            .get(&at.board)
            .and_then(|rows| rows.get(&at.row))
            .and_then(|found| found.art.iter().find(|art| art.id == id))
            .cloned()
            .ok_or_else(|| NOT_KEPT.to_owned())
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
    let picture = Picture {
        file: &saved.path,
        url: saved.image_url.as_str(),
        page: saved.page.as_ref().map(tauri::Url::as_str),
        artist: None,
    };
    let event = match save(app, &search.at, &search.settings, picture).await {
        Ok(row) => ThemedEvent::Saved {
            board: search.at.board.clone(),
            row: search.at.row,
            saved: Box::new(row),
        },
        Err(message) => ThemedEvent::Failed { message },
    };
    let _ = std::fs::remove_file(&saved.path);
    report(app, search, event);
}

/// A picture that was downloaded for a row.
struct Picture<'a> {
    file: &'a Path,
    url: &'a str,
    page: Option<&'a str>,
    /// Who made it, where something other than its page says.
    artist: Option<&'a str>,
}

/// Makes `picture` a row's art, and answers with the row as it then is.
async fn save(app: &AppHandle, at: &RowAt, settings: &Settings, picture: Picture<'_>) -> CommandResult<BoardRow> {
    let themed = &app.state::<AppState>().themed;
    let _changing = themed.changing.lock().await;
    let mut board = themed.load(&at.board)?;
    let row = row_mut(&mut board, at)?.clone();
    let pick = save_pick(
        settings,
        &board,
        &row,
        picture.file,
        picture.url,
        picture.page,
        picture.artist,
    )
    .await
    .map_err(|e| e.to_string())?;
    show(app, &pick);
    let old = row.pick;
    let row = row_mut(&mut board, at)?;
    row.choose(pick.clone());
    let row = row.clone();
    let changed = themed.save(&board);
    // The board on disk names one of the two files, and the other goes.
    if changed.is_err() {
        discard(&pick, old.as_ref()).await;
    } else if let Some(old) = &old {
        discard(old, Some(&pick)).await;
    }
    changed?;
    Ok(row)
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
        // The rest isn't asked for here, and the list may have said it.
        list.theme.name = theme.name;
        list.theme.search = theme.search;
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
    state.themed.boards.delete(&id).map_err(|e| e.to_string())?;
    let searching = lock(&state.themed.searching);
    if searching.board == id {
        searching.cancel.cancel();
    }
    drop(searching);
    lock(&state.themed.found).remove(&id);
    Ok(())
}

/// Changes a board's title, or what its theme is and how it's searched for.
#[tauri::command]
pub async fn edit_board(state: State<'_, AppState>, id: String, edit: BoardEdit) -> CommandResult<Board> {
    let _changing = state.themed.changing.lock().await;
    let mut board = state.themed.load(&id)?;
    board.apply(edit);
    state.themed.save(&board)?;
    Ok(board)
}

/// Gives a row whose name no card has the card `name` names. Answers with the
/// board, which gets another row for each other face the card has.
#[tauri::command]
pub async fn correct_board_card(
    state: State<'_, AppState>,
    board: String,
    row: u32,
    name: String,
    settings: Settings,
) -> CommandResult<Board> {
    let cards = state.cards.current();
    let card = board::find_card(&state.http, cards.as_deref(), &settings, &name)
        .await
        .map_err(|e| format!("Couldn't look the card up: {e}"))?
        .ok_or_else(|| format!("No card is called {}.", name.trim()))?;
    let _changing = state.themed.changing.lock().await;
    let mut board = state.themed.load(&board)?;
    board.correct_card(row as usize, &card).map_err(|e| e.to_string())?;
    state.themed.save(&board)?;
    Ok(board)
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
    let name = name_of(row_mut(&mut board, &at)?);
    let url = search_url(site, &wish, &board.theme).ok_or("Say what to look for first.")?;
    let title = format!("Find art for {name} on {}", site.name());
    look_in_window(
        &app,
        url,
        &title,
        ThemedSearch {
            at,
            name,
            settings,
            events: on_event,
        },
    )
}

/// What a row's art is for, as the user knows it.
fn name_of(row: &BoardRow) -> String {
    match row.nickname.as_str() {
        "" => row.name.clone(),
        nickname => nickname.to_owned(),
    }
}

/// Opens the finder window on `url`, with what the user saves there going to
/// `search`'s row.
fn look_in_window(app: &AppHandle, url: tauri::Url, title: &str, search: ThemedSearch) -> CommandResult<()> {
    *lock(&app.state::<AppState>().search) = Some(Looking::Themed(search));
    finder::open(app, url, title, crate::on_saved, crate::on_page).map_err(|e| e.to_string())?;
    Ok(())
}

/// Looks for the art of every row of a board that still needs some, on the
/// sites that let an app ask, and answers with which rows those are. What's
/// found for each arrives on `on_event`, ending with `Finished`. A search
/// already going stops.
#[tauri::command]
pub fn search_board_art(
    app: AppHandle,
    state: State<AppState>,
    board: String,
    settings: Settings,
    on_event: Channel<SearchEvent>,
) -> CommandResult<Vec<u32>> {
    let board = state.themed.load(&board)?;
    let rows: Vec<u32> = (0..)
        .zip(&board.rows)
        .filter(|(_, row)| row.is_wanting())
        .map(|(at, _)| at)
        .collect();
    let wanting = rows.clone();
    let cancel = CancellationToken::new();
    let search = DeckSearch {
        board: board.id.clone(),
        cancel: cancel.clone(),
        by_hand: HashSet::new(),
    };
    std::mem::replace(&mut *lock(&state.themed.searching), search)
        .cancel
        .cancel();
    let dir = finder::found_art_dir(&app).map_err(|e| e.to_string())?;
    tauri::async_runtime::spawn(async move {
        let state = app.state::<AppState>();
        let finder = Finder::new(&state.http, board.theme, settings.brave_key.as_deref(), &dir);
        let at = |row| RowAt {
            board: board.id.clone(),
            row,
        };
        let found = |row, art: Option<Vec<Candidate>>| {
            // What's stopped, or its board deleted, keeps nothing more.
            if cancel.is_cancelled() {
                return;
            }
            let art = art.filter(|_| !state.themed.is_by_hand(&at(row)));
            let _ = on_event.send(match art {
                Some(art) => SearchEvent::Found {
                    row,
                    art: state.themed.keep_found(at(row), art),
                },
                None => SearchEvent::Skipped { row },
            });
        };
        finder
            .find_all(rows, &cancel, &|row| state.themed.wanting(&at(row)), &found)
            .await;
        let _ = on_event.send(SearchEvent::Finished {
            trouble: finder.trouble(),
        });
    });
    Ok(wanting)
}

/// Stops the search for a whole board's art. What it has found stays.
#[tauri::command]
pub fn stop_board_search(state: State<AppState>) {
    lock(&state.themed.searching).cancel.cancel();
}

/// Looks for one row's art: `wish`, on the sites that let an app ask. With `more`,
/// for what it hasn't found yet, to show as well.
#[tauri::command]
pub async fn search_row_art(
    app: AppHandle,
    state: State<'_, AppState>,
    board: String,
    row: u32,
    wish: String,
    more: bool,
    settings: Settings,
) -> CommandResult<RowArt> {
    let at = RowAt { board, row };
    let mut board = state.themed.load(&at.board)?;
    let row = row_mut(&mut board, &at)?.clone();
    if wish.trim().is_empty() {
        return Err("Say what to look for first.".into());
    }
    let dir = finder::found_art_dir(&app).map_err(|e| e.to_string())?;
    let finder = Finder::new(&state.http, board.theme, settings.brave_key.as_deref(), &dir);
    state.themed.look_by_hand(&at);
    let (art, from, ended) = if more {
        let (shown, mut rest) = state.themed.found_so_far(&at);
        let more = finder.find_more(&row, &wish, &shown, &mut rest).await;
        state.themed.look_by_hand(&at);
        let ended = rest.has_ended();
        let (art, from) = state.themed.keep_more(&at, &shown, more, rest);
        (art, from, ended)
    } else {
        let art = finder.find(&row, Some(&wish)).await;
        // Again, for a search of the board that began meanwhile.
        state.themed.look_by_hand(&at);
        (state.themed.keep_found(at, art), 0, false)
    };
    Ok(RowArt {
        art,
        from: u32::try_from(from).unwrap_or(u32::MAX),
        ended,
        trouble: finder.trouble(),
    })
}

/// Downloads the picture `id` that was found for a row, for the user to see it
/// large.
#[tauri::command]
pub async fn view_found_art(
    app: AppHandle,
    state: State<'_, AppState>,
    board: String,
    row: u32,
    id: u32,
) -> CommandResult<FullArt> {
    let at = RowAt { board, row };
    let art = state.themed.found(&at, id)?;
    let dir = finder::found_art_dir(&app).map_err(|e| e.to_string())?;
    let full = find::download(&state.http, &art, &dir)
        .await
        .map_err(|e| e.to_string())?;
    // Unless another search of the row has taken its place, and it's about to go.
    state.themed.found(&at, id)?;
    Ok(FullArt::from(&*full))
}

/// Downloads the picture `id` that was found for a row, unless the user has seen
/// it large, and makes it the row's art.
#[tauri::command]
pub async fn pick_found_art(
    app: AppHandle,
    state: State<'_, AppState>,
    board: String,
    row: u32,
    id: u32,
    settings: Settings,
) -> CommandResult<BoardRow> {
    let at = RowAt { board, row };
    let art = state.themed.found(&at, id)?;
    // Where the user can be shown it too, if they look at it meanwhile.
    let dir = finder::found_art_dir(&app).map_err(|e| e.to_string())?;
    let file = find::download(&state.http, &art, &dir)
        .await
        .map_err(|e| e.to_string())?;
    let picture = Picture {
        file: file.path(),
        url: &art.image,
        page: art.page.as_deref(),
        artist: Some(&art.artist),
    };
    save(&app, &at, &settings, picture).await
}

/// Opens the page of the picture `id` that was found for a row in the finder
/// window, where the user can save a larger copy.
///
/// Async for the reason [`find_themed_art`] is.
#[tauri::command]
pub async fn open_found_art(
    app: AppHandle,
    state: State<'_, AppState>,
    board: String,
    row: u32,
    id: u32,
    settings: Settings,
    on_event: Channel<ThemedEvent>,
) -> CommandResult<()> {
    let at = RowAt { board, row };
    let page = state
        .themed
        .found(&at, id)?
        .page
        .ok_or("There's no page for that picture.")?;
    let url = tauri::Url::parse(&page)
        .ok()
        .filter(|url| matches!(url.scheme(), "http" | "https"))
        .ok_or_else(|| format!("{page} isn't a web page."))?;
    let mut board = state.themed.load(&at.board)?;
    let name = name_of(row_mut(&mut board, &at)?);
    let title = format!("Find art for {name}");
    look_in_window(
        &app,
        url,
        &title,
        ThemedSearch {
            at,
            name,
            settings,
            events: on_event,
        },
    )
}

/// Where a key for Brave's search comes from.
const BRAVE_KEYS: &str = "https://api-dashboard.search.brave.com/app/keys";

/// Opens the page to get a key for Brave's search, in the system's browser.
#[tauri::command]
pub fn open_brave_keys(app: AppHandle) -> CommandResult<()> {
    app.opener()
        .open_url(BRAVE_KEYS, None::<&str>)
        .map_err(|e| e.to_string())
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
