//! Looks for art of a [`BoardRow`]'s wishes on the sites that let an app do so,
//! for the user to choose from small pictures.
//!
//! Each site is asked slowly, and one that refuses is left alone for the rest
//! of the search ([`Http::search`]). Sites whose terms forbid it, ArtStation
//! and Pixiv among them, are never asked: the user looks through those in the
//! finder window ([`super::search`]). What's found is kept only while the app
//! runs, as Brave's terms want of its results.

mod sites;
mod thumb;
mod wiki;

use std::{
    collections::{BTreeMap, HashSet},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU32, Ordering},
        Arc, Mutex, MutexGuard,
    },
    time::{Duration, SystemTime},
};

use futures::{future::join_all, stream, StreamExt};
use reqwest::Url;
use serde::Serialize;
use tokio::sync::{OnceCell, Semaphore};
use tokio_util::sync::CancellationToken;
use ts_rs::TS;

use super::{
    board::BoardRow,
    save::{artist_from_page, PrintQuality, PrintSize},
    wishlist::{Theme, WishKind},
};
use crate::{
    engine::TempFile,
    http::{is_refusal, Http},
    imagesize::{image_size, ImageSize},
    manual::is_web_url,
    text::fold,
    Error, Result,
};
use sites::Query;
use thumb::Look;
pub use thumb::PictureFile;

/// Where a picture was found.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum FoundSite {
    /// One of [`Theme::wikis`].
    Wiki,
    Danbooru,
    Wallhaven,
    Deviantart,
    Bluesky,
    Safebooru,
    /// A web image search, with the user's own key for it.
    Web,
}

impl FoundSite {
    /// Those asked first, in the order they take turns to be shown.
    const FIRST: [Self; 5] = [
        Self::Wiki,
        Self::Danbooru,
        Self::Wallhaven,
        Self::Bluesky,
        Self::Safebooru,
    ];
    /// The same, for one row the user is looking for: DeviantArt refuses after a
    /// few dozen searches, so a whole board's search asks it only for what the
    /// others have too little of.
    const ALL: [Self; 6] = [
        Self::Wiki,
        Self::Danbooru,
        Self::Wallhaven,
        Self::Deviantart,
        Self::Bluesky,
        Self::Safebooru,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Wiki => "Wiki",
            Self::Danbooru => "Danbooru",
            Self::Wallhaven => "Wallhaven",
            Self::Deviantart => "DeviantArt",
            Self::Bluesky => "Bluesky",
            Self::Safebooru => "Safebooru.org",
            Self::Web => "Web search",
        }
    }
}

/// A picture that could be a row's art.
#[derive(Debug, Clone)]
pub struct Candidate {
    /// Names it while the app runs; see [`FoundArt::id`].
    pub id: u32,
    pub site: FoundSite,
    /// The largest copy the site gives.
    pub image: String,
    /// A small one.
    thumb: String,
    /// Where a person can see it: the artist's own page, when that's known.
    pub page: Option<String>,
    /// The page `image` is on, for a site that only shows it there.
    referer: Option<String>,
    title: String,
    /// Blank when nobody says.
    pub artist: String,
    size: Option<ImageSize>,
    official: bool,
    larger_on_page: bool,
    maybe_generated: bool,
    year: Option<u16>,
    /// Everything it's called or tagged, for [`Theme::leave_out`].
    words: String,
    md5: Option<String>,
    look: Option<Look>,
    /// The small picture as it's shown.
    shown: Option<Arc<PictureFile>>,
    /// The picture itself, once it's been asked for. Every copy of this shares it,
    /// so it's downloaded once.
    full: Arc<OnceCell<Arc<PictureFile>>>,
}

/// A [`Candidate`] as the board shows it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct FoundArt {
    /// What to ask for it by.
    pub id: u32,
    pub site: FoundSite,
    /// The small picture's file.
    pub path: String,
    /// What it's called, or shows; may be blank.
    pub title: String,
    pub artist: String,
    pub size: Option<ImageSize>,
    pub print: Option<PrintSize>,
    /// Whether it's from the theme's own makers.
    pub official: bool,
    /// Whether its page may have a larger copy than would be saved.
    pub larger_on_page: bool,
    /// Whether it's from where, and when, many pictures are generated: a reason
    /// to look at its page, and no more than that.
    pub maybe_generated: bool,
    /// The year it was posted.
    pub year: Option<u16>,
    pub has_page: bool,
}

impl From<&Candidate> for FoundArt {
    fn from(found: &Candidate) -> Self {
        Self {
            id: found.id,
            site: found.site,
            path: found
                .shown
                .as_ref()
                .map(|small| small.path().to_string_lossy().into_owned())
                .unwrap_or_default(),
            title: found.title.clone(),
            artist: found.artist.clone(),
            size: found.size,
            print: found.size.map(PrintSize::of),
            official: found.official,
            larger_on_page: found.larger_on_page,
            maybe_generated: found.maybe_generated,
            year: found.year,
            has_page: found.page.is_some(),
        }
    }
}

/// A picture that was found, whole, for the user to see it large.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct FullArt {
    pub path: String,
    /// As measured: some sites don't say, or say what isn't so.
    pub size: Option<ImageSize>,
    pub print: Option<PrintSize>,
}

impl From<&PictureFile> for FullArt {
    fn from(file: &PictureFile) -> Self {
        Self {
            path: file.path().to_string_lossy().into_owned(),
            size: file.size,
            print: file.size.map(PrintSize::of),
        }
    }
}

/// Why a site couldn't be searched, or not for every row.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SiteTrouble {
    pub site: String,
    pub message: String,
}

/// What a search for one row found, and why any site couldn't be searched.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct RowArt {
    pub art: Vec<FoundArt>,
    pub trouble: Vec<SiteTrouble>,
}

/// How a search for a board's art is going.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(tag = "event", rename_all = "camelCase")]
#[ts(export)]
pub enum SearchEvent {
    /// Row `row` has been looked for, and `art` is what there is.
    Found { row: u32, art: Vec<FoundArt> },
    /// Row `row` needs nothing from this search any more.
    Skipped { row: u32 },
    /// There's no more to come.
    Finished { trouble: Vec<SiteTrouble> },
}

/// Numbers candidates for the whole session.
static NEXT_ID: AtomicU32 = AtomicU32::new(1);

/// At most this many of a site's pictures are shown for one wish.
const PER_SITE: usize = 6;
/// At most this many are shown for a row.
const PER_ROW: usize = 24;
/// With this many that print well enough, a row's other names aren't tried.
const ENOUGH: usize = 6;
/// At most this many of a row's names are tried.
const NAMES: usize = 3;
/// Smaller than this, a picture couldn't be used even enlarged.
const LEAST_DPI: u32 = 150;
/// How many rows are looked for at once: as many as keep every site's queue busy.
const ROWS_AT_ONCE: usize = 4;
const THUMBS_AT_ONCE: usize = 8;
/// A small picture slower than this is done without: a row waits for all of its.
const THUMB_TIMEOUT: Duration = Duration::from_secs(20);
/// A site that fails this many times is left alone.
const MOST_ERRORS: u32 = 3;

impl Candidate {
    fn on(site: FoundSite) -> Self {
        Self {
            id: NEXT_ID.fetch_add(1, Ordering::Relaxed),
            site,
            image: String::new(),
            thumb: String::new(),
            page: None,
            referer: None,
            title: String::new(),
            artist: String::new(),
            size: None,
            official: false,
            larger_on_page: false,
            maybe_generated: false,
            year: None,
            words: String::new(),
            md5: None,
            look: None,
            shown: None,
            full: Arc::default(),
        }
    }

    /// Whether it would print at 300 DPI, or might: some sites don't give a size.
    fn is_large_enough(&self) -> bool {
        self.size
            .map_or(true, |size| PrintSize::of(size).quality != PrintQuality::Small)
    }

    fn is_usable(&self, theme: &Theme) -> bool {
        let words = format!(" {} ", fold(&format!("{} {}", self.title, self.words)));
        is_web_url(&self.image)
            && is_web_url(&self.thumb)
            && self.size.map_or(true, |size| PrintSize::of(size).dpi >= LEAST_DPI)
            && !theme
                .left_out()
                .map(fold)
                .any(|word| !word.is_empty() && words.contains(&format!(" {word} ")))
    }

    /// Whether it's certain to be the same picture as `other`.
    fn is_same_file(&self, other: &Self) -> bool {
        self.image == other.image || (self.md5.is_some() && self.md5 == other.md5)
    }

    /// Whether it's the better copy, of the same picture as `other`.
    fn is_larger(&self, other: &Self) -> bool {
        let area = |size: ImageSize| u64::from(size.width) * u64::from(size.height);
        match (self.size, other.size) {
            // A little larger is only another crop.
            (Some(own), Some(others)) => area(own) > area(others) + area(others) / 10,
            // Bluesky, which often doesn't say, has them up to 2,000 pixels long.
            (Some(own), None) => own.width.max(own.height) >= 2000,
            (None, _) => false,
        }
    }

    /// Takes the larger copy of `other`, the same picture from elsewhere, if it
    /// is, and what more is known of it. What's shown stays what would be saved.
    fn absorb(&mut self, mut other: Self) {
        if other.is_larger(self) {
            std::mem::swap(self, &mut other);
            // The first is as likely to be the artist's, unless there's a larger
            // one still on the other.
            if other.page.is_some() && !self.larger_on_page {
                self.page = other.page.take();
            }
            if self.title.is_empty() {
                self.title = std::mem::take(&mut other.title);
            }
            // Only the same file is known before its small picture is fetched.
            if self.shown.is_none() {
                self.shown = other.shown.take();
                self.look = other.look;
            }
        }
        self.official |= other.official;
        // Somewhere it wouldn't be if it were.
        self.maybe_generated &= other.maybe_generated;
        if self.artist.is_empty() {
            self.artist = other.artist.clone();
        }
        self.year = match (self.year, other.year) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        };
        if self.page.is_none() {
            self.page = other.page;
        }
    }
}

/// Looks for a deck's art.
pub struct Finder<'a> {
    http: &'a Http,
    theme: Theme,
    /// The user's key for Brave's search.
    web_key: Option<String>,
    /// Where the small pictures go.
    dir: PathBuf,
    wikis: OnceCell<Vec<Url>>,
    /// What went wrong at each site, or wiki, by name.
    troubles: Mutex<BTreeMap<String, Trouble>>,
    fetching: Semaphore,
}

#[derive(Default)]
struct Trouble {
    errors: u32,
    message: String,
}

impl<'a> Finder<'a> {
    pub fn new(http: &'a Http, theme: Theme, web_key: Option<&str>, dir: &Path) -> Self {
        Self {
            http,
            theme,
            web_key: web_key.map(str::trim).filter(|key| !key.is_empty()).map(str::to_owned),
            dir: dir.to_owned(),
            wikis: OnceCell::new(),
            troubles: Mutex::default(),
            fetching: Semaphore::new(THUMBS_AT_ONCE),
        }
    }

    /// Looks for each of `rows`, by its place on the board, and hands on what was
    /// found for each as it is. `row` gives one as it is when its turn comes: a
    /// board's search takes minutes, and the user goes on meanwhile. Without one,
    /// `None` is handed on. Ends early if `cancel` is.
    pub async fn find_all(
        &self,
        rows: Vec<u32>,
        cancel: &CancellationToken,
        row: &(dyn Fn(u32) -> Option<BoardRow> + Sync),
        found: &(dyn Fn(u32, Option<Vec<Candidate>>) + Sync),
    ) {
        stream::iter(rows)
            .take_until(cancel.cancelled())
            .for_each_concurrent(ROWS_AT_ONCE, |at| async move {
                let Some(row) = row(at) else {
                    return found(at, None);
                };
                tokio::select! {
                    () = cancel.cancelled() => {}
                    art = self.find(&row, None) => found(at, Some(art)),
                }
            })
            .await;
    }

    /// Looks for art of `row`: of `wish`, or without one, of each of the row's
    /// own names in turn until there's enough. With the user's key, the web is
    /// searched for what's found nowhere else.
    pub async fn find(&self, row: &BoardRow, wish: Option<&str>) -> Vec<Candidate> {
        let names = match wish {
            Some(wish) => vec![(wish, kind_of(row, wish))],
            None => names_of(row),
        };
        let sites: &[FoundSite] = if wish.is_some() {
            &FoundSite::ALL
        } else {
            &FoundSite::FIRST
        };
        let mut found: Vec<Candidate> = Vec::new();
        for (wish, kind) in &names {
            let query = Query {
                wish,
                kind: *kind,
                theme: &self.theme,
            };
            let lists = join_all(sites.iter().map(|&site| self.ask(site, &query))).await;
            found = self.show(found, in_turns(lists)).await;
            if has_enough(&found) {
                break;
            }
        }
        if let Some((wish, kind)) = names.first() {
            let query = Query {
                wish,
                kind: *kind,
                theme: &self.theme,
            };
            if !has_enough(&found) && !sites.contains(&FoundSite::Deviantart) {
                let more = self.ask(FoundSite::Deviantart, &query).await;
                found = self.show(found, more).await;
            }
            if self.web_key.is_some() && !found.iter().any(Candidate::is_large_enough) {
                let more = self.ask(FoundSite::Web, &query).await;
                found = self.show(found, more).await;
            }
        }
        // The rest is only worth a look if there's nothing better.
        found.sort_by_key(|art| !art.is_large_enough());
        found.truncate(PER_ROW);
        found
    }

    /// Why any site couldn't be searched.
    pub fn trouble(&self) -> Vec<SiteTrouble> {
        self.troubles()
            .iter()
            .map(|(site, trouble)| SiteTrouble {
                site: site.clone(),
                message: trouble.message.clone(),
            })
            .collect()
    }

    fn troubles(&self) -> MutexGuard<'_, BTreeMap<String, Trouble>> {
        self.troubles.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn is_left_alone(&self, site: &str) -> bool {
        self.troubles()
            .get(site)
            .is_some_and(|trouble| trouble.errors >= MOST_ERRORS)
    }

    fn note_trouble(&self, site: &str, error: &Error) {
        let (message, refused) = explain(error);
        let mut troubles = self.troubles();
        let trouble = troubles.entry(site.to_owned()).or_default();
        trouble.errors += if refused { MOST_ERRORS } else { 1 };
        trouble.message = message;
    }

    /// What `site` has for `query`: nothing, if it can't be asked.
    async fn ask(&self, site: FoundSite, query: &Query<'_>) -> Vec<Candidate> {
        if self.is_left_alone(site.name()) {
            return Vec::new();
        }
        let answer = match site {
            FoundSite::Wiki => Ok(self.ask_wikis(query).await),
            FoundSite::Danbooru => sites::danbooru(self.http, query).await,
            FoundSite::Wallhaven => sites::wallhaven(self.http, query).await,
            FoundSite::Deviantart => sites::deviantart(self.http, query).await,
            FoundSite::Bluesky => sites::bluesky(self.http, query).await,
            FoundSite::Safebooru => sites::safebooru(self.http, query).await,
            FoundSite::Web => sites::web(self.http, query, self.web_key.as_deref().unwrap_or_default()).await,
        };
        match answer {
            Ok(mut found) => {
                found.retain(|art| art.is_usable(&self.theme));
                found.truncate(if site == FoundSite::Web { PER_ROW } else { PER_SITE });
                for art in &mut found {
                    if art.artist.is_empty() {
                        art.artist = art.page.as_deref().and_then(artist_from_page).unwrap_or_default();
                    }
                }
                found
            }
            Err(error) => {
                self.note_trouble(site.name(), &error);
                Vec::new()
            }
        }
    }

    /// What each wiki has. One that fails is left alone without the others.
    async fn ask_wikis(&self, query: &Query<'_>) -> Vec<Candidate> {
        // Looked for once, whatever comes of it.
        let find = || async {
            let wikis = wiki::wikis(self.http, &self.theme).await;
            for (address, error) in &wikis.missing {
                self.note_trouble(address, error);
            }
            wikis.apis
        };
        let mut lists = Vec::new();
        for wiki in self.wikis.get_or_init(find).await {
            let name = wiki.authority();
            if self.is_left_alone(name) {
                continue;
            }
            match wiki::search(self.http, wiki, query).await {
                Ok(found) => lists.push(found),
                Err(error) => self.note_trouble(name, &error),
            }
        }
        in_turns(lists)
    }

    /// `shown`, and those of `more` that aren't the same pictures, with their
    /// small pictures fetched. One that has none any more is left out.
    async fn show(&self, mut shown: Vec<Candidate>, more: Vec<Candidate>) -> Vec<Candidate> {
        let mut new: Vec<Candidate> = Vec::new();
        for art in more {
            let mut others = shown.iter_mut().chain(new.iter_mut());
            match others.find(|other| other.is_same_file(&art)) {
                Some(other) => other.absorb(art),
                None => new.push(art),
            }
        }
        let fetched: Vec<Option<Candidate>> = stream::iter(new)
            .map(|art| self.fetch_thumb(art))
            .buffered(THUMBS_AT_ONCE)
            .collect()
            .await;
        for art in fetched.into_iter().flatten() {
            let same = |other: &&mut Candidate| match (&other.look, &art.look) {
                (Some(a), Some(b)) => a.is_same(b),
                _ => false,
            };
            match shown.iter_mut().find(same) {
                Some(other) => other.absorb(art),
                None => shown.push(art),
            }
        }
        shown
    }

    async fn fetch_thumb(&self, mut art: Candidate) -> Option<Candidate> {
        let _fetching = self.fetching.acquire().await.ok()?;
        tokio::fs::create_dir_all(&self.dir).await.ok()?;
        let temp = TempFile::beside(&self.dir);
        // Fandom refuses requests that say they come from elsewhere.
        tokio::time::timeout(THUMB_TIMEOUT, self.http.preview(&art.thumb, temp.path()))
            .await
            .ok()?
            .ok()??;
        // Both files are the thread's, so they go even if nobody waits for it.
        let shown = PictureFile::at(self.dir.join(format!("found-{}.jpg", art.id)));
        let (look, shown) = tokio::task::spawn_blocking(move || {
            let look = thumb::shrink(temp.path(), shown.path());
            look.map(|look| (look, shown))
        })
        .await
        .ok()?
        .ok()?;
        art.look = Some(look);
        art.shown = Some(Arc::new(shown));
        Some(art)
    }
}

/// How long nothing has been put in a folder of found pictures when a crash is
/// taken to have left it. A copy of the app can be left open for days, and one
/// that's closed clears its own.
const LEFT_BEHIND: Duration = Duration::from_secs(7 * 24 * 60 * 60);

/// Deletes the folders in `dir`, one for each running copy of the app to find
/// pictures in, that nothing has been put in for a week.
pub fn clear_left_behind(dir: &Path, now: SystemTime) {
    for entry in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let age = entry.metadata().and_then(|folder| folder.modified()).ok();
        let age = age.and_then(|changed| now.duration_since(changed).ok());
        if age.is_some_and(|age| age > LEFT_BEHIND) {
            let _ = std::fs::remove_dir_all(entry.path());
        }
    }
}

/// The picture itself, in a file in `dir`: to look at, or for
/// [`super::save::save_pick`] to save as a row's. Asked for again, or while it's on
/// its way, it's the same file.
pub async fn download(http: &Http, art: &Candidate, dir: &Path) -> Result<Arc<PictureFile>> {
    art.full.get_or_try_init(|| fetch(http, art, dir)).await.cloned()
}

async fn fetch(http: &Http, art: &Candidate, dir: &Path) -> Result<Arc<PictureFile>> {
    tokio::fs::create_dir_all(dir).await?;
    let temp = TempFile::beside(dir);
    let kind = http
        .download_from(&art.image, art.referer.as_deref(), temp.path())
        .await?
        .ok_or_else(|| Error::Other("It isn't there any more".into()))?;
    let mut full = PictureFile::at(dir.join(format!("full-{}.{}", art.id, kind.extension())));
    tokio::fs::rename(temp.path(), full.path()).await?;
    temp.keep();
    full.size = image_size(full.path(), kind);
    Ok(Arc::new(full))
}

/// What went wrong, as the user is told it, and whether the site said no
/// rather than just failed.
fn explain(error: &Error) -> (String, bool) {
    match error {
        Error::Status { status, detail, .. } => {
            // Brave says 422 of a key it doesn't know, and 402 when it isn't paid.
            let refused = is_refusal(*status) || matches!(status, 402 | 422);
            let message = match (status, detail) {
                (429, _) => "it's been asked too much for now".to_owned(),
                (_, Some(detail)) => detail.trim_end_matches('.').to_owned(),
                _ if refused => format!("it refused (HTTP {status})"),
                _ => format!("it failed (HTTP {status})"),
            };
            (message, refused)
        }
        Error::Network(_) => ("it couldn't be reached".to_owned(), false),
        Error::Json(_) | Error::Invalid { .. } => ("its answer couldn't be read".to_owned(), false),
        // It would be the same for the next row.
        error => (error.to_string(), true),
    }
}

/// Whether there's enough to choose from that prints well.
fn has_enough(found: &[Candidate]) -> bool {
    found.iter().filter(|art| art.is_large_enough()).count() >= ENOUGH
}

/// What kind of thing the row says `wish` is.
fn kind_of(row: &BoardRow, wish: &str) -> Option<WishKind> {
    let wish = wish.trim().to_lowercase();
    let is = |name: &String| name.to_lowercase() == wish;
    row.wishes
        .iter()
        .find(|other| is(&other.name) || other.aliases.iter().any(is))?
        .kind
}

/// The names to look for `row` by: each wish's own, then their other ones.
fn names_of(row: &BoardRow) -> Vec<(&str, Option<WishKind>)> {
    let own = row.wishes.iter().map(|wish| (wish.name.as_str(), wish.kind));
    let others = row
        .wishes
        .iter()
        .flat_map(|wish| wish.aliases.iter().map(|alias| (alias.as_str(), wish.kind)));
    let mut seen = HashSet::new();
    own.chain(others)
        .filter(|(name, _)| !name.trim().is_empty() && seen.insert(name.to_lowercase()))
        .take(NAMES)
        .collect()
}

/// The first of each list, then the second of each, and so on: no site's best
/// is below another's sixth.
fn in_turns(lists: Vec<Vec<Candidate>>) -> Vec<Candidate> {
    let mut lists: Vec<_> = lists.into_iter().map(Vec::into_iter).collect();
    let mut turns = Vec::new();
    loop {
        let before = turns.len();
        turns.extend(lists.iter_mut().filter_map(Iterator::next));
        if turns.len() == before {
            return turns;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::themed::wishlist::Wish;

    fn art(site: FoundSite, page: &str, width: u32, height: u32) -> Candidate {
        Candidate {
            image: format!("https://example.com/{}/{page}/{width}.jpg", site.name()),
            thumb: "https://example.com/small.jpg".into(),
            page: Some(page.into()),
            size: Some(ImageSize { width, height }),
            ..Candidate::on(site)
        }
    }

    #[test]
    fn takes_turns_between_sites() {
        let list = |site, count| (0..count).map(|_| art(site, "https://a.example", 9, 9)).collect();
        let turns = in_turns(vec![
            list(FoundSite::Wiki, 1),
            list(FoundSite::Danbooru, 3),
            list(FoundSite::Bluesky, 2),
        ]);
        let sites: Vec<&str> = turns.iter().map(|art| art.site.name()).collect();
        assert_eq!(
            sites,
            ["Wiki", "Danbooru", "Bluesky", "Danbooru", "Bluesky", "Danbooru"]
        );
    }

    #[test]
    fn knows_a_file_from_two_sites() {
        let danbooru = Candidate {
            md5: Some("abc".into()),
            ..art(FoundSite::Danbooru, "https://x.com/jane/status/12", 2000, 1500)
        };
        let other = |md5: Option<&str>| Candidate {
            md5: md5.map(str::to_owned),
            ..art(FoundSite::Safebooru, "https://x.com/jane/status/12", 2000, 1500)
        };
        assert!(danbooru.is_same_file(&other(Some("abc"))));
        // The same post can be of several pictures.
        assert!(!danbooru.is_same_file(&other(Some("abd"))));
        assert!(!other(None).is_same_file(&Candidate {
            image: "https://example.com/b.jpg".into(),
            ..other(None)
        }));
    }

    #[test]
    fn keeps_the_larger_copy_and_whoever_is_credited() {
        let mut small = Candidate {
            year: Some(2021),
            ..art(FoundSite::Wallhaven, "https://wallhaven.cc/w/a", 1000, 700)
        };
        small.absorb(Candidate {
            artist: "jane".into(),
            year: Some(2019),
            official: true,
            ..art(FoundSite::Danbooru, "https://x.com/jane/status/1", 4000, 2800)
        });
        assert_eq!((small.site, small.size.unwrap().width), (FoundSite::Danbooru, 4000));
        assert_eq!(
            (small.artist.as_str(), small.year, small.official),
            ("jane", Some(2019), true)
        );

        small.absorb(art(
            FoundSite::Deviantart,
            "https://www.deviantart.com/a/art/b-1",
            4100,
            2800,
        ));
        assert_eq!(small.site, FoundSite::Danbooru);
    }

    #[test]
    fn clears_only_what_a_crash_left() {
        let dir = tempfile::tempdir().unwrap();
        clear_left_behind(&dir.path().join("missing"), SystemTime::now());
        let other = dir.path().join("12");
        std::fs::create_dir(&other).unwrap();
        std::fs::write(other.join("found-1.jpg"), "").unwrap();
        // Another window's.
        clear_left_behind(dir.path(), SystemTime::now());
        assert!(other.join("found-1.jpg").exists());
        clear_left_behind(dir.path(), SystemTime::now() + 2 * LEFT_BEHIND);
        assert!(!other.exists());
    }

    #[test]
    fn saves_what_it_shows() {
        let shown = |name: &str| Some(Arc::new(PictureFile::at(name.into())));
        let mut first = Candidate {
            shown: shown("first.jpg"),
            ..art(FoundSite::Deviantart, "https://www.deviantart.com/a/art/b-1", 1000, 700)
        };
        first.absorb(Candidate {
            shown: shown("web.jpg"),
            referer: Some("https://jane.example".into()),
            ..art(FoundSite::Web, "https://jane.example", 4000, 2800)
        });
        assert!(FoundArt::from(&first).path.ends_with("web.jpg"));
        assert_eq!(first.referer.as_deref(), Some("https://jane.example"));

        // The same file, said to be larger: there's nothing else to show.
        first.absorb(art(FoundSite::Web, "https://jane.example", 5000, 3500));
        assert_eq!(first.size.unwrap().width, 5000);
        assert!(FoundArt::from(&first).path.ends_with("web.jpg"));

        // A post that doesn't say its size isn't thrown over for a small copy.
        let mut unsaid = Candidate {
            size: None,
            ..art(FoundSite::Bluesky, "https://bsky.app/a", 1, 1)
        };
        unsaid.absorb(art(FoundSite::Deviantart, "https://www.deviantart.com/a", 1000, 700));
        assert_eq!(unsaid.site, FoundSite::Bluesky);
        unsaid.absorb(art(FoundSite::Danbooru, "https://x.com/a", 4000, 2800));
        assert_eq!(unsaid.site, FoundSite::Danbooru);
    }

    #[test]
    fn leaves_out_what_the_theme_says_and_what_cant_print() {
        let theme = Theme {
            leave_out: "Chibi, fan game".into(),
            ..Theme::default()
        };
        let tagged = |words: &str| Candidate {
            words: words.into(),
            ..art(FoundSite::Danbooru, "https://a.example", 2000, 1500)
        };
        assert!(tagged("link chibiusa").is_usable(&theme));
        assert!(!tagged("link (chibi) sword").is_usable(&theme));
        assert!(!tagged("a Fan-Game's Link").is_usable(&Theme {
            leave_out: "fan game's".into(),
            ..Theme::default()
        }));
        // 110 pixels of a rupee.
        assert!(!art(FoundSite::Wiki, "https://a.example", 110, 180).is_usable(&theme));
        let page_made = Candidate {
            image: "data:image/png;base64,".into(),
            ..tagged("")
        };
        assert!(!page_made.is_usable(&theme));
    }

    #[test]
    fn tries_each_wish_before_other_names() {
        let mut row: BoardRow = serde_json::from_value(serde_json::json!({
            "card": 0, "name": "Forest", "quantity": 1, "face": null, "nickname": "", "from": "",
            "idea": "decided", "wishes": [], "notes": "", "link": "", "artist": "", "pick": null,
        }))
        .unwrap();
        assert!(names_of(&row).is_empty());
        row.wishes = vec![
            Wish {
                kind: Some(WishKind::Location),
                aliases: vec!["Forest of Children".into(), "Woods".into()],
                ..Wish::named("Kokiri Forest")
            },
            Wish::named("Lost Woods"),
            Wish::named("lost woods"),
        ];
        assert_eq!(
            names_of(&row),
            [
                ("Kokiri Forest", Some(WishKind::Location)),
                ("Lost Woods", None),
                ("Forest of Children", Some(WishKind::Location)),
            ]
        );
        assert_eq!(kind_of(&row, "woods"), Some(WishKind::Location));
        row.wishes[0].aliases.push("Île Koholint".into());
        assert_eq!(kind_of(&row, " île koholint"), Some(WishKind::Location));
    }
}
