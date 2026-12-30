//! Saves the art picked for a [`BoardRow`].
//!
//! It's kept apart from [`crate::manual`], which saves a larger copy of a
//! card's own art: this art is meant to be different, so it isn't checked
//! against the card's, and the history never hears of it. Otherwise a later
//! run of the same card would get it. Its folder is its own too, so a run
//! can't replace it.

use std::path::{Path, PathBuf};

use reqwest::Url;
use serde::{Deserialize, Serialize};
use tokio::io::AsyncReadExt;
use ts_rs::TS;

use super::{
    board::{Board, BoardRow, RowFace},
    search::is_search,
};
use crate::{
    engine::{output_dir_for, PathReserver, TempFile},
    faces::UNKNOWN_ARTIST,
    http::ImageKind,
    imagesize::{image_size, ImageSize},
    manual::is_web_url,
    naming::{file_stem, NameParts},
    settings::Settings,
    Error, Result,
};

/// The folder themed art goes in, whatever [`Settings::source_folders`] says:
/// a run may replace any file of the same name in the folder it saves in.
const FOLDER: &str = "themed";

/// The art picked for a [`BoardRow`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PickedArt {
    pub path: String,
    /// Blank when nobody has said who made it.
    pub artist: String,
    /// Where the image was downloaded from, if it can be again.
    pub url: Option<String>,
    /// The page it was on, unless that was a search.
    pub page: Option<String>,
    pub size: Option<ImageSize>,
    /// How it would print; `None` if its size couldn't be read.
    pub print: Option<PrintSize>,
    /// Which of the row's picks it is, from 1. A new one can take the path of
    /// the last, so the path doesn't tell them apart.
    #[serde(default)]
    pub version: u32,
    /// How long its file was when it was saved; not known of one an earlier
    /// version saved.
    #[serde(default)]
    #[ts(skip)]
    pub bytes: Option<u64>,
}

impl PickedArt {
    /// Whether what's at its path is still the file that was saved. The user may
    /// have moved that, and another deck's art taken its name since; or edited
    /// it, and then it's theirs. Neither is to be replaced, renamed or deleted.
    fn is_untouched(&self) -> bool {
        let now = std::fs::metadata(&self.path).map(|file| file.len());
        !matches!((self.bytes, now), (Some(bytes), Ok(now)) if now != bytes)
    }
}

/// How a picture would print, cropped to fill a normal card's art box.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct PrintSize {
    pub dpi: u32,
    pub quality: PrintQuality,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum PrintQuality {
    /// 600 DPI and up.
    Good,
    /// 300 DPI and up.
    Usable,
    Small,
}

/// What a picture can fill without losing much of it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum ArtShape {
    /// A normal card's art box, 1.37 to 1.
    Wide,
    Square,
    /// A whole card, 0.74 to 1 with its bleed.
    Tall,
}

/// How many times as wide as it's tall a picture is that isn't square: about
/// halfway to the art box. A tall one is that much taller than it's wide.
const WIDE: f32 = 1.17;
/// With more than this it's a strip, which would lose over a third of itself.
const WIDEST: f32 = 2.05;

impl ArtShape {
    /// How many times as wide as they're tall pictures of this shape are.
    pub fn aspects(self) -> std::ops::RangeInclusive<f32> {
        match self {
            Self::Wide => WIDE..=WIDEST,
            Self::Square => 1.0 / WIDE..=WIDE,
            Self::Tall => 1.0 / WIDEST..=1.0 / WIDE,
        }
    }

    /// The shape of a picture `aspect` times as wide as it's tall; `None` of a
    /// strip, which suits no card.
    pub fn of(aspect: f32) -> Option<Self> {
        [Self::Square, Self::Wide, Self::Tall]
            .into_iter()
            .find(|shape| shape.aspects().contains(&aspect))
    }
}

/// The art box of Card Anvil's M15 frame at [`SHEET_DPI`], in pixels.
const ART_BOX: (u32, u32) = (2512, 1839);
const SHEET_DPI: u32 = 1200;

impl PrintSize {
    pub fn of(size: ImageSize) -> Self {
        let across = |pixels: u32, of: u32| u64::from(SHEET_DPI) * u64::from(pixels) / u64::from(of);
        // The side that has to be stretched the most to fill the box.
        let dpi = across(size.width, ART_BOX.0).min(across(size.height, ART_BOX.1));
        Self {
            dpi: u32::try_from(dpi).unwrap_or(u32::MAX),
            quality: match dpi {
                600.. => PrintQuality::Good,
                300.. => PrintQuality::Usable,
                _ => PrintQuality::Small,
            },
        }
    }
}

/// Saves the image at `downloaded`, which the user picked at `image_url` on
/// `page`, as the art of `row`, a row of `board`, by `artist`, or whoever `page`
/// says when that isn't known. `downloaded` is left where it
/// is, and so is the file of the row's last pick, unless this one takes its
/// name: once the board is saved, [`discard`] it.
pub async fn save_pick(
    settings: &Settings,
    board: &Board,
    row: &BoardRow,
    downloaded: &Path,
    image_url: &str,
    page: Option<&str>,
    artist: Option<&str>,
) -> Result<PickedArt> {
    let face = face_of(row)?;
    let mut head = Vec::with_capacity(12);
    tokio::fs::File::open(downloaded)
        .await?
        .take(12)
        .read_to_end(&mut head)
        .await?;
    let kind = ImageKind::sniff(&head).ok_or_else(|| Error::Invalid {
        url: image_url.to_owned(),
        reason: "it isn't a JPEG, PNG or WebP image".into(),
    })?;
    let page = page
        .filter(|page| is_web_url(page) && !is_search(page))
        .map(str::to_owned);
    let artist = artist
        .map(str::to_owned)
        .filter(|artist| !artist.is_empty())
        .or_else(|| page.as_deref().and_then(artist_from_page))
        // The list's credit is for the picture it links.
        .or_else(|| (!row.link.is_empty() && page.as_deref() == Some(&row.link)).then(|| row.artist.clone()))
        .unwrap_or_default();

    let dir = folder(settings, board);
    tokio::fs::create_dir_all(&dir).await?;
    let temp = TempFile::beside(&dir);
    tokio::fs::copy(downloaded, temp.path()).await?;
    let size = image_size(temp.path(), kind);
    let bytes = tokio::fs::metadata(temp.path()).await?.len();
    let old = row.pick.as_ref().filter(|pick| pick.is_untouched());
    let old = old.map(|pick| Path::new(&pick.path));
    let path = path_for(settings, &dir, face, &artist, kind.extension(), old);
    tokio::fs::rename(temp.path(), &path).await?;
    temp.keep();
    Ok(PickedArt {
        path: path.to_string_lossy().into_owned(),
        artist,
        url: Some(image_url).filter(|url| is_web_url(url)).map(str::to_owned),
        page,
        size,
        print: size.map(PrintSize::of),
        version: row.pick.as_ref().map_or(0, |pick| pick.version) + 1,
        bytes: Some(bytes),
    })
}

/// Deletes the file of `unused`, which isn't a row's pick any more, or never
/// became it, unless `kept` is the same file, or it isn't the file that was saved
/// any more. One that can't be deleted, because another program has it open, only
/// stays behind.
pub async fn discard(unused: &PickedArt, kept: Option<&PickedArt>) {
    let path = Path::new(&unused.path);
    if unused.is_untouched() && !kept.is_some_and(|kept| same_file(path, Path::new(&kept.path))) {
        let _ = tokio::fs::remove_file(path).await;
    }
}

/// The row's pick, credited to `artist`, and its file renamed to match.
pub async fn credit(settings: &Settings, row: &BoardRow, artist: &str) -> Result<PickedArt> {
    let face = face_of(row)?;
    let pick = row
        .pick
        .clone()
        .ok_or_else(|| Error::Other(format!("{} has no art yet", face.name)))?;
    let artist = artist.trim();
    if !pick.is_untouched() {
        return Ok(PickedArt {
            artist: artist.to_owned(),
            ..pick
        });
    }
    let old = PathBuf::from(&pick.path);
    let dir = old.parent().unwrap_or(Path::new("."));
    let extension = old.extension().unwrap_or_default().to_string_lossy();
    let path = path_for(settings, dir, face, artist, &extension, Some(&old));
    if path != old {
        match tokio::fs::rename(&old, &path).await {
            // A file the user moved or deleted is theirs to miss.
            Err(error) if error.kind() != std::io::ErrorKind::NotFound => return Err(error.into()),
            _ => {}
        }
    }
    Ok(PickedArt {
        path: path.to_string_lossy().into_owned(),
        artist: artist.to_owned(),
        ..pick
    })
}

fn face_of(row: &BoardRow) -> Result<&RowFace> {
    row.face
        .as_ref()
        .ok_or_else(|| Error::Other(format!("No card is called {}, so it can't have art", row.name)))
}

fn folder(settings: &Settings, board: &Board) -> PathBuf {
    output_dir_for(Some(&board.title), settings).join(FOLDER)
}

/// Whether both paths lead to one file: on Windows and macOS, `jane.png` and
/// `Jane.png` do.
fn same_file(a: &Path, b: &Path) -> bool {
    a == b || matches!((a.canonicalize(), b.canonicalize()), (Ok(a), Ok(b)) if a == b)
}

/// Where the face's art by `artist` goes: never over a file but `old`, the
/// one it replaces, whatever the settings say. Two of a deck's rows can be
/// the same printing, each with art of its own.
fn path_for(
    settings: &Settings,
    dir: &Path,
    face: &RowFace,
    artist: &str,
    extension: &str,
    old: Option<&Path>,
) -> PathBuf {
    let stem = file_stem(
        &settings.naming,
        &NameParts {
            name: &face.name,
            artist: if artist.is_empty() { UNKNOWN_ARTIST } else { artist },
            set: &face.set,
            number: &face.number,
        },
    );
    let wanted = dir.join(format!("{stem}.{extension}"));
    let overwrite = old.is_some_and(|old| same_file(old, &wanted));
    PathReserver::default().reserve(dir, &stem, extension, overwrite)
}

/// Who made the art on a page, where its address says: the account it's
/// posted under.
pub fn artist_from_page(page: &str) -> Option<String> {
    let url = Url::parse(page).ok()?;
    let host = url.host_str()?.trim_start_matches("www.");
    let path: Vec<&str> = url.path_segments()?.collect();
    let artist = match (host, path.as_slice()) {
        ("deviantart.com", [user, "art", ..]) => user,
        ("x.com" | "twitter.com", [user, "status", ..]) => user,
        ("bsky.app", ["profile", user, "post", ..]) => user,
        _ => host
            .strip_suffix(".artstation.com")
            .filter(|user| !user.starts_with("cdn") && !user.contains('.'))?,
    };
    Some(artist)
        // A Bluesky account without a name of its own.
        .filter(|artist| !artist.is_empty() && !artist.starts_with("did:"))
        .map(str::to_owned)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::themed::wishlist::{Idea, RowShape, Wish};

    fn row() -> BoardRow {
        BoardRow {
            card: 0,
            name: "Sol Ring".into(),
            quantity: 1,
            face: Some(RowFace {
                name: "Sol Ring".into(),
                set: "TRC".into(),
                number: "499".into(),
                index: 0,
                split_half: false,
            }),
            nickname: "The Triforce".into(),
            from: String::new(),
            idea: Idea::Decided,
            wishes: vec![Wish::named("Triforce")],
            notes: String::new(),
            link: String::new(),
            artist: String::new(),
            shape: RowShape::Deck,
            pick: None,
        }
    }

    /// One deck's pick was moved away, and another's took its name.
    #[tokio::test]
    async fn leaves_a_file_that_isnt_its_own_any_more() {
        let dir = tempfile::tempdir().unwrap();
        let (settings, board) = setup(dir.path());
        let images = [(100, 80), (200, 100), (300, 200)].map(|(width, height)| {
            let name = format!("{width}.png");
            png(dir.path(), &name, width, height)
        });
        let save = |row: BoardRow, image: &Path| {
            let (settings, board, image) = (settings.clone(), board.clone(), image.to_owned());
            async move {
                let url = "https://example.com/a.png";
                save_pick(&settings, &board, &row, &image, url, None, None)
                    .await
                    .unwrap()
            }
        };
        let first = save(row(), &images[0]).await;
        std::fs::rename(&first.path, dir.path().join("mine.png")).unwrap();
        let others = save(row(), &images[1]).await;
        assert_eq!(others.path, first.path);

        let mut ours = row();
        ours.pick = Some(first.clone());
        let again = save(ours.clone(), &images[2]).await;
        assert_ne!(again.path, others.path);
        discard(&first, Some(&again)).await;
        let credited = credit(&settings, &ours, "jane").await.unwrap();
        assert_eq!((credited.path, credited.artist.as_str()), (first.path, "jane"));
        assert_eq!(std::fs::read(&others.path).unwrap(), std::fs::read(&images[1]).unwrap());
    }

    fn png(dir: &Path, name: &str, width: u32, height: u32) -> PathBuf {
        let path = dir.join(name);
        image::RgbImage::new(width, height).save(&path).unwrap();
        path
    }

    fn setup(dir: &Path) -> (Settings, Board) {
        let settings = Settings {
            output_dir: dir.join("out").to_string_lossy().into_owned(),
            naming: "NAME (ARTIST) [SET] {NUMBER}".into(),
            list_folders: true,
            // A pick has a folder of its own even so.
            source_folders: false,
            // A run may replace files of the same name; a pick doesn't.
            overwrite: true,
            ..Settings::default()
        };
        let board = Board {
            title: "Hyrule".into(),
            ..Board::default()
        };
        (settings, board)
    }

    #[tokio::test]
    async fn saves_replaces_and_credits_a_pick() {
        let dir = tempfile::tempdir().unwrap();
        let (settings, board) = setup(dir.path());
        let folder = dir.path().join("out").join("Hyrule").join("themed");
        let path = |name: &str| folder.join(name).to_string_lossy().into_owned();
        let page = "https://www.deviantart.com/jane/art/Triforce-1";
        let first = png(dir.path(), "first.png", 1256, 1839);

        let mut row = row();
        let pick = save_pick(
            &settings,
            &board,
            &row,
            &first,
            "https://cdn.example.com/1.png",
            Some(page),
            None,
        )
        .await
        .unwrap();
        assert_eq!(pick.path, path("Sol Ring (jane) [TRC] {499}.png"));
        assert_eq!((pick.artist.as_str(), pick.page.as_deref()), ("jane", Some(page)));
        assert_eq!(pick.url.as_deref(), Some("https://cdn.example.com/1.png"));
        assert_eq!(
            pick.print,
            Some(PrintSize {
                dpi: 600,
                quality: PrintQuality::Good
            })
        );
        assert!(first.exists());

        // Another row for the same printing leaves the first's file alone.
        let other = save_pick(&settings, &board, &row, &first, "blob:https://x/1", Some(page), None)
            .await
            .unwrap();
        assert_eq!(other.path, path("Sol Ring (jane) [TRC] {499} (1).png"));
        assert_eq!(other.url, None);

        // A new pick takes the place of its old one.
        row.pick = Some(pick.clone());
        let second = png(dir.path(), "second.png", 200, 100);
        let pick = save_pick(
            &settings,
            &board,
            &row,
            &second,
            "https://cdn.example.com/2.png",
            None,
            None,
        )
        .await
        .unwrap();
        assert_eq!(pick.path, path("Sol Ring (Unknown Artist) [TRC] {499}.png"));
        assert_eq!(pick.artist, "");
        assert_eq!(pick.print.unwrap().quality, PrintQuality::Small);
        assert_eq!((row.pick.as_ref().unwrap().version, pick.version), (1, 2));
        // The old one is there until the board is saved.
        let old = row.pick.replace(pick.clone()).unwrap();
        assert!(Path::new(&old.path).exists());
        discard(&old, Some(&pick)).await;
        assert!(!Path::new(&old.path).exists() && Path::new(&pick.path).exists());

        // The next can have its name, and is told apart by its version.
        let again = save_pick(
            &settings,
            &board,
            &row,
            &first,
            "https://cdn.example.com/1.png",
            None,
            None,
        )
        .await
        .unwrap();
        assert_eq!((&again.path, again.version), (&pick.path, 3));
        discard(&pick, Some(&again)).await;
        assert!(Path::new(&again.path).exists());

        row.pick = Some(again.clone());
        let credited = credit(&settings, &row, " Mary Major ").await.unwrap();
        assert_eq!(credited.path, path("Sol Ring (Mary Major) [TRC] {499}.png"));
        assert_eq!(credited.artist, "Mary Major");
        assert!(Path::new(&credited.path).exists() && !Path::new(&again.path).exists());
        // Credited to the same artist again, it keeps its name.
        row.pick = Some(credited.clone());
        assert_eq!(credit(&settings, &row, "Mary Major").await.unwrap(), credited);
        // With only the capitals changed too, though the name is taken: by itself.
        let capitals = credit(&settings, &row, "mary major").await.unwrap();
        assert_eq!(capitals.path, path("Sol Ring (mary major) [TRC] {499}.png"));
        assert!(Path::new(&capitals.path).exists());
        assert_eq!(std::fs::read_dir(&folder).unwrap().count(), 2);
    }

    #[tokio::test]
    async fn turns_down_what_it_cant_save() {
        let dir = tempfile::tempdir().unwrap();
        let (settings, board) = setup(dir.path());
        let text = dir.path().join("page.html");
        std::fs::write(&text, "<!doctype html>").unwrap();
        let save = |row: BoardRow| {
            let (settings, board, text) = (settings.clone(), board.clone(), text.clone());
            async move {
                save_pick(&settings, &board, &row, &text, "https://example.com/", None, None)
                    .await
                    .unwrap_err()
                    .to_string()
            }
        };
        assert!(save(row()).await.contains("isn't a JPEG, PNG or WebP"));
        let unknown = BoardRow { face: None, ..row() };
        assert!(save(unknown).await.contains("No card is called Sol Ring"));
        assert!(!dir.path().join("out").exists());
    }

    #[tokio::test]
    async fn takes_the_lists_credit_for_the_picture_it_links() {
        let dir = tempfile::tempdir().unwrap();
        let (settings, board) = setup(dir.path());
        let image = png(dir.path(), "a.png", 10, 10);
        let row = BoardRow {
            link: "https://example.com/art".into(),
            artist: "Jane Doe".into(),
            ..row()
        };
        for (page, artist) in [
            ("https://example.com/art", "Jane Doe"),
            ("https://example.com/other", ""),
        ] {
            let pick = save_pick(
                &settings,
                &board,
                &row,
                &image,
                "https://example.com/a.png",
                Some(page),
                None,
            )
            .await
            .unwrap();
            assert_eq!(pick.artist, artist);
        }
    }

    #[tokio::test]
    async fn doesnt_take_a_search_for_a_pictures_page() {
        let dir = tempfile::tempdir().unwrap();
        let (settings, board) = setup(dir.path());
        let image = png(dir.path(), "a.png", 10, 10);
        let search = "https://www.google.com/search?udm=2&q=Triforce";
        let pick = save_pick(
            &settings,
            &board,
            &row(),
            &image,
            "https://example.com/a.png",
            Some(search),
            None,
        )
        .await
        .unwrap();
        assert_eq!(
            (pick.page, pick.url.as_deref()),
            (None, Some("https://example.com/a.png"))
        );
    }

    #[test]
    fn judges_the_side_that_stretches_most() {
        let dpi = |width, height| PrintSize::of(ImageSize { width, height }).dpi;
        assert_eq!(dpi(2512, 1839), 1200);
        assert_eq!(dpi(5024, 1839), 1200);
        assert_eq!(dpi(628, 1839), 300);
        assert_eq!(dpi(0, 0), 0);
    }

    #[test]
    fn reads_the_artist_from_the_address() {
        let artist = |page: &str| artist_from_page(page).unwrap_or_default();
        assert_eq!(artist("https://www.deviantart.com/jane/art/Triforce-1"), "jane");
        assert_eq!(artist("https://jane.artstation.com/projects/abc"), "jane");
        assert_eq!(artist("https://x.com/jane/status/123?s=20"), "jane");
        assert_eq!(
            artist("https://bsky.app/profile/jane.bsky.social/post/3k"),
            "jane.bsky.social"
        );
        for page in [
            "https://www.deviantart.com/search?q=art",
            "https://www.artstation.com/artwork/abc",
            "https://cdna.artstation.com/p/1.jpg",
            "https://bsky.app/profile/did:plc:abc/post/3k",
            "https://example.com/jane/art/1",
            "nonsense",
        ] {
            assert_eq!(artist(page), "", "{page}");
        }
    }
}
