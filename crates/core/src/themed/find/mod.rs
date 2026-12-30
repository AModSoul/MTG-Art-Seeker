//! Looks for art of a [`BoardRow`]'s wishes on the sites that let an app do so,
//! for the user to choose from small pictures.
//!
//! Each site is asked slowly, and one that refuses is left alone for the rest
//! of the search ([`Http::search`]). Sites whose terms forbid it, ArtStation
//! and Pixiv among them, are never asked: the user looks through those in the
//! finder window ([`super::search`]). What's found is kept only while the app
//! runs, as Brave's terms want of its results.

pub mod kept;
mod sites;
mod thumb;
mod wiki;

use std::{
    collections::{BTreeMap, HashMap, HashSet},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU32, Ordering},
        Arc, LazyLock, Mutex, MutexGuard,
    },
    time::{Duration, SystemTime},
};

use futures::{future::join_all, stream, StreamExt};
use regex::Regex;
use reqwest::Url;
use serde::Serialize;
use tokio::sync::{OnceCell, Semaphore};
use tokio_util::sync::CancellationToken;
use ts_rs::TS;

use super::{
    board::BoardRow,
    save::{artist_from_page, ArtShape, PrintQuality, PrintSize},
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

    /// Whether it rates its pictures well enough to be asked for only what's safe
    /// for work.
    fn is_rated(self) -> bool {
        self != Self::Bluesky
    }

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
    /// Its width over its height, from a site that says that but not its size.
    aspect: Option<f32>,
    official: bool,
    larger_on_page: bool,
    maybe_generated: bool,
    /// Whether the search that found it could find what isn't safe for work.
    nsfw: bool,
    /// Whether nobody says it's for everyone, or someone says it isn't.
    maybe_adult: bool,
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
    /// `None` for a strip, which suits no card.
    pub shape: Option<ArtShape>,
    /// Whether it's from the theme's own makers.
    pub official: bool,
    /// Whether its page may have a larger copy than would be saved.
    pub larger_on_page: bool,
    /// Whether it's from where, and when, many pictures are generated: a reason
    /// to look at its page, and no more than that.
    pub maybe_generated: bool,
    /// Whether the search that found it could find what isn't safe for work.
    pub nsfw: bool,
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
            shape: found.aspect().and_then(ArtShape::of),
            official: found.official,
            larger_on_page: found.larger_on_page,
            maybe_generated: found.maybe_generated,
            nsfw: found.nsfw,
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
    /// Where those begin in `art` that a search for more has added.
    pub from: u32,
    /// Whether a search for more that added nothing had asked for all there is.
    pub ended: bool,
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

/// Words for pictures that sexualise the young, which are never shown, whatever the
/// user allows.
const NEVER: [&str; 4] = ["loli", "lolicon", "shotacon", "toddlercon"];
/// Words for the young, and more for the same that also mean something else (Shota is
/// a name). They're never shown of a picture that isn't known to be for everyone.
const YOUNG: [&str; 13] = [
    "shota",
    "underage",
    "minor",
    "minors",
    "young",
    "child",
    "children",
    "kid",
    "kids",
    "toddler",
    "baby",
    "preteen",
    "schoolgirl",
];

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
/// At most this many of a site's pages are asked for in a round of finding more.
const PAGES_AT_ONCE: u32 = 2;
/// With this many pages in a row that have nothing of use, a site has no more.
const EMPTY_PAGES: u32 = 3;
/// At most this many rounds are gone through to find anything new.
const ROUNDS: usize = 3;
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
            aspect: None,
            official: false,
            larger_on_page: false,
            maybe_generated: false,
            nsfw: false,
            maybe_adult: false,
            year: None,
            words: String::new(),
            md5: None,
            look: None,
            shown: None,
            full: Arc::default(),
        }
    }

    /// Its width over its height. When the site doesn't say, it isn't known until
    /// its small picture is here.
    fn aspect(&self) -> Option<f32> {
        self.size
            .map(ImageSize::aspect)
            .or(self.aspect)
            .or_else(|| Some(self.look?.aspect))
    }

    /// Whether it's the shape the theme wants, as far as is known.
    fn fits(&self, theme: &Theme) -> bool {
        match (theme.shape, self.aspect()) {
            (Some(shape), Some(aspect)) => shape.aspects().contains(&aspect),
            _ => true,
        }
    }

    /// Whether it would print at 300 DPI, or might: some sites don't give a size.
    fn is_large_enough(&self) -> bool {
        self.size
            .map_or(true, |size| PrintSize::of(size).quality != PrintQuality::Small)
    }

    fn is_usable(&self, theme: &Theme) -> bool {
        let words = format!(" {} ", fold(&format!("{} {}", self.title, self.words)));
        let has = |word: &str| words.contains(&format!(" {word} "));
        is_web_url(&self.image)
            && is_web_url(&self.thumb)
            && self.size.map_or(true, |size| PrintSize::of(size).dpi >= LEAST_DPI)
            && self.fits(theme)
            && !NEVER.into_iter().any(has)
            && !(self.maybe_adult && (YOUNG.into_iter().any(has) || self.is_young_in_japanese()))
            && !theme.left_out().map(fold).any(|word| !word.is_empty() && has(&word))
    }

    /// [`YOUNG`] in Japanese, which has no spaces. The first two are also in other
    /// words written in katakana, such as Gloria and Florida.
    fn is_young_in_japanese(&self) -> bool {
        static YOUNG: LazyLock<Regex> = LazyLock::new(|| {
            Regex::new("(^|[^ァ-ヶー])(ロリ|ショタ)(コン|[^ァ-ヶー]|$)|幼女|子供").expect("a valid pattern")
        });
        YOUNG.is_match(&self.title) || YOUNG.is_match(&self.words)
    }

    /// Whether it's certain to be the same picture as `other`.
    fn is_same_file(&self, other: &Self) -> bool {
        self.image == other.image || (self.md5.is_some() && self.md5 == other.md5)
    }

    /// Whether it looks the same as `other`.
    fn looks_like(&self, other: &Self) -> bool {
        matches!((&self.look, &other.look), (Some(a), Some(b)) if a.is_same(b))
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

    /// Whether `other` is the same picture, and no better a copy.
    fn is_as_good(&self, other: &Self) -> bool {
        (self.is_same_file(other) || self.looks_like(other)) && !other.is_larger(self)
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
    /// Whether what isn't safe for work may be found.
    nsfw: bool,
    /// Where the small pictures go.
    dir: PathBuf,
    /// Those that answer, and whether any didn't.
    wikis: OnceCell<(Vec<Url>, bool)>,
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
            nsfw: false,
            dir: dir.to_owned(),
            wikis: OnceCell::new(),
            troubles: Mutex::default(),
            fetching: Semaphore::new(THUMBS_AT_ONCE),
        }
    }

    /// Lets what isn't safe for work be found too, if `allow`.
    #[must_use]
    pub fn allowing_nsfw(mut self, allow: bool) -> Self {
        self.nsfw = allow;
        self
    }

    /// Those of `sites` that may be asked.
    fn allowed(&self, sites: &[FoundSite]) -> Vec<FoundSite> {
        sites
            .iter()
            .copied()
            .filter(|site| self.nsfw || site.is_rated())
            .collect()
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
        let sites = self.allowed(if wish.is_some() {
            &FoundSite::ALL
        } else {
            &FoundSite::FIRST
        });
        let theme = &self.theme_for(row);
        let mut found: Vec<Candidate> = Vec::new();
        for (wish, kind) in &names {
            let query = Query {
                wish,
                kind: *kind,
                theme,
                more: None,
                nsfw: self.nsfw,
            };
            let lists = join_all(sites.iter().map(|&site| self.ask(site, &query))).await;
            found = self.show(theme, found, in_turns(lists)).await;
            if has_enough(&found) {
                break;
            }
        }
        if let Some((wish, kind)) = names.first() {
            let query = Query {
                wish,
                kind: *kind,
                theme,
                more: None,
                nsfw: self.nsfw,
            };
            if !has_enough(&found) && !sites.contains(&FoundSite::Deviantart) {
                let more = self.ask(FoundSite::Deviantart, &query).await;
                found = self.show(theme, found, more).await;
            }
            if self.web_key.is_some() && !found.iter().any(Candidate::is_large_enough) {
                let more = self.ask(FoundSite::Web, &query).await;
                found = self.show(theme, found, more).await;
            }
        }
        // The rest is only worth a look if there's nothing better.
        found.sort_by_key(|art| !art.is_large_enough());
        found.truncate(PER_ROW);
        found
    }

    /// Looks for more art of `wish` than `shown`, for `row`: the next best of each
    /// site, then what's on its next page. `rest` is what's left from the last
    /// time, if it was for the same. Unless [`Rest::has_ended`], there may be more.
    pub async fn find_more(&self, row: &BoardRow, wish: &str, shown: &[Candidate], rest: &mut Rest) -> Vec<Candidate> {
        let kind = kind_of(row, wish);
        let theme = &self.theme_for(row);
        let of = (wish.trim().to_lowercase(), kind, theme.clone(), self.nsfw);
        if rest.of.as_ref() != Some(&of) {
            *rest = Rest {
                of: Some(of),
                sites: HashMap::new(),
            };
        }
        let query = Query {
            wish,
            kind,
            theme,
            more: None,
            nsfw: self.nsfw,
        };
        let is_new = |art: &Candidate| !shown.iter().any(|other| other.is_as_good(art));
        let mut more = Vec::new();
        for _ in 0..ROUNDS {
            let asked: Vec<_> = self
                .allowed(&FoundSite::ALL)
                .into_iter()
                .map(|site| self.next(site, query, shown, rest.sites.remove(&site).unwrap_or_default()))
                .collect();
            let mut lists = Vec::new();
            for (site, next, left) in join_all(asked).await {
                rest.sites.insert(site, left);
                lists.push(next);
            }
            more = self.show(theme, more, in_turns(lists)).await;
            if self.web_key.is_some() && !more.iter().any(|art| art.is_large_enough() && is_new(art)) {
                let left = rest.sites.remove(&FoundSite::Web).unwrap_or_default();
                let (site, next, left) = self.next(FoundSite::Web, query, shown, left).await;
                rest.sites.insert(site, left);
                more = self.show(theme, more, next).await;
            }
            // Those that only look like what's shown aren't told apart until now.
            if more.iter().any(is_new) || rest.has_ended() {
                break;
            }
        }
        more.sort_by_key(|art| !art.is_large_enough());
        more
    }

    /// The theme, with the shape that `row` wants.
    fn theme_for(&self, row: &BoardRow) -> Theme {
        Theme {
            shape: row.shape.in_deck(self.theme.shape),
            ..self.theme.clone()
        }
    }

    /// The next of `site`'s pictures after `shown`, and what's then left of them.
    async fn next(
        &self,
        site: FoundSite,
        query: Query<'_>,
        shown: &[Candidate],
        mut left: SiteRest,
    ) -> (FoundSite, Vec<Candidate>, SiteRest) {
        let most = most_of(site);
        // Another site may have shown the same since.
        left.spare
            .retain(|art| !shown.iter().any(|other| other.is_same_file(art)));
        left.failed = false;
        for _ in 0..PAGES_AT_ONCE {
            if left.spare.len() >= most || left.empty >= EMPTY_PAGES {
                break;
            }
            let query = Query {
                more: Some(left.pages + 1),
                ..query
            };
            let Some(page) = self.ask_page(site, &query).await else {
                left.failed = true;
                break;
            };
            left.pages += 1;
            left.empty = if page.is_empty() { left.empty + 1 } else { 0 };
            for art in page {
                if !shown.iter().chain(&left.spare).any(|other| other.is_same_file(&art)) {
                    left.spare.push(art);
                }
            }
        }
        let next = left.spare.drain(..most.min(left.spare.len())).collect();
        (site, next, left)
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

    /// The best `site` has for `query`: nothing, if it can't be asked.
    async fn ask(&self, site: FoundSite, query: &Query<'_>) -> Vec<Candidate> {
        let mut found = self.ask_page(site, query).await.unwrap_or_default();
        found.truncate(most_of(site));
        found
    }

    /// All that `site` answers `query` with that could be used, best first; `None`
    /// if it can't be asked.
    async fn ask_page(&self, site: FoundSite, query: &Query<'_>) -> Option<Vec<Candidate>> {
        if self.is_left_alone(site.name()) {
            return None;
        }
        let answer = match site {
            FoundSite::Wiki => Ok(self.ask_wikis(query).await?),
            FoundSite::Danbooru => sites::danbooru(self.http, query).await,
            FoundSite::Wallhaven => sites::wallhaven(self.http, query).await,
            FoundSite::Deviantart => sites::deviantart(self.http, query).await,
            FoundSite::Bluesky => sites::bluesky(self.http, query).await,
            FoundSite::Safebooru => sites::safebooru(self.http, query).await,
            FoundSite::Web => sites::web(self.http, query, self.web_key.as_deref().unwrap_or_default()).await,
        };
        match answer {
            Ok(mut found) => {
                found.retain(|art| art.is_usable(query.theme));
                for art in &mut found {
                    art.nsfw = self.nsfw;
                    if art.artist.is_empty() {
                        art.artist = art.page.as_deref().and_then(artist_from_page).unwrap_or_default();
                    }
                }
                Some(found)
            }
            Err(error) => {
                self.note_trouble(site.name(), &error);
                None
            }
        }
    }

    /// What each wiki has. One that fails is left alone without the others; `None`
    /// if that leaves nothing.
    async fn ask_wikis(&self, query: &Query<'_>) -> Option<Vec<Candidate>> {
        // Looked for once, whatever comes of it.
        let find = || async {
            let wikis = wiki::wikis(self.http, &self.theme).await;
            for (address, error) in &wikis.missing {
                self.note_trouble(address, error);
            }
            (wikis.apis, !wikis.missing.is_empty())
        };
        let mut lists = Vec::new();
        let (wikis, mut failed) = self.wikis.get_or_init(find).await;
        for wiki in wikis {
            let name = wiki.authority();
            if self.is_left_alone(name) {
                failed = true;
                continue;
            }
            match wiki::search(self.http, wiki, query).await {
                Ok(found) => lists.push(found),
                Err(error) => {
                    self.note_trouble(name, &error);
                    failed = true;
                }
            }
        }
        let found = in_turns(lists);
        (!failed || !found.is_empty()).then_some(found)
    }

    /// `shown`, and those of `more` that aren't the same pictures, with their
    /// small pictures fetched. One that has none any more is left out.
    async fn show(&self, theme: &Theme, mut shown: Vec<Candidate>, more: Vec<Candidate>) -> Vec<Candidate> {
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
            // Only now is it known of some.
            if !art.fits(theme) {
                continue;
            }
            match shown.iter_mut().find(|other| other.looks_like(&art)) {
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

/// What a search for more of one wish's art has yet to show.
#[derive(Debug, Default)]
pub struct Rest {
    /// The wish, what kind of thing it is, and how it was looked for: the last is
    /// whether what isn't safe for work could be found.
    of: Option<(String, Option<WishKind>, Theme, bool)>,
    sites: HashMap<FoundSite, SiteRest>,
}

impl Rest {
    /// Whether no site has any more, of those that could be asked.
    pub fn has_ended(&self) -> bool {
        self.sites
            .values()
            .all(|left| left.spare.is_empty() && (left.failed || left.empty >= EMPTY_PAGES))
    }
}

#[derive(Debug, Default)]
struct SiteRest {
    /// How many of its pages have been asked for.
    pages: u32,
    /// How many of the last had nothing in them that could be used.
    empty: u32,
    /// Whether it couldn't be asked, the last time.
    failed: bool,
    /// The best first, page by page.
    spare: Vec<Candidate>,
}

/// Adds `more` to a row's `art`. What's there stays as it is, since the user may
/// be looking at it: of the same picture, only a larger copy is added.
pub fn add(art: &mut Vec<Candidate>, more: Vec<Candidate>) {
    for new in more {
        match art.iter_mut().find(|other| other.is_as_good(&new)) {
            Some(other) => other.absorb(new),
            None => art.push(new),
        }
    }
}

/// At most how many of `site`'s pictures are shown at once.
fn most_of(site: FoundSite) -> usize {
    if site == FoundSite::Web {
        PER_ROW
    } else {
        PER_SITE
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
    fn says_what_shape_a_picture_is() {
        let shape = |width, height| FoundArt::from(&art(FoundSite::Wiki, "a", width, height)).shape;
        // Card Anvil's M15 art box, and its whole sheet.
        assert_eq!(shape(2512, 1839), Some(ArtShape::Wide));
        assert_eq!(shape(3264, 4440), Some(ArtShape::Tall));
        assert_eq!(shape(1100, 1000), Some(ArtShape::Square));
        assert_eq!(shape(1000, 1100), Some(ArtShape::Square));
        // A screen's, and a phone's.
        assert_eq!(shape(1920, 1080), Some(ArtShape::Wide));
        assert_eq!(shape(1080, 1920), Some(ArtShape::Tall));
        // Two screens', and a long comic's.
        assert_eq!(shape(3840, 1080), None);
        assert_eq!(shape(800, 4000), None);

        // A site that doesn't say how large it is: as its small picture is.
        let dir = tempfile::tempdir().unwrap();
        let small = dir.path().join("a.png");
        image::RgbImage::new(300, 450).save(&small).unwrap();
        let unsaid = Candidate {
            size: None,
            look: Some(thumb::shrink(&small, &dir.path().join("a.jpg")).unwrap()),
            ..art(FoundSite::Bluesky, "a", 1, 1)
        };
        assert_eq!(FoundArt::from(&unsaid).shape, Some(ArtShape::Tall));

        let theme = |shape| Theme {
            shape,
            ..Theme::default()
        };
        assert!(unsaid.is_usable(&theme(Some(ArtShape::Tall))) && !unsaid.is_usable(&theme(Some(ArtShape::Wide))));
        assert!(unsaid.is_usable(&theme(None)));
        // It may be, as far as anyone knows yet.
        let unknown = Candidate { look: None, ..unsaid };
        assert!(unknown.is_usable(&theme(Some(ArtShape::Wide))));
    }

    #[test]
    fn adds_more_without_changing_whats_there() {
        let mut shown = vec![art(FoundSite::Danbooru, "https://x.com/jane/status/1", 2000, 1500)];
        shown[0].md5 = Some("abc".into());
        let id = shown[0].id;
        let copy = |width, height| Candidate {
            md5: Some("abc".into()),
            artist: "jane".into(),
            ..art(FoundSite::Safebooru, "https://a.example", width, height)
        };
        add(&mut shown, vec![copy(1000, 750)]);
        assert_eq!((shown.len(), shown[0].id, shown[0].artist.as_str()), (1, id, "jane"));
        add(&mut shown, vec![copy(4000, 3000), art(FoundSite::Wiki, "b", 900, 900)]);
        assert_eq!((shown.len(), shown[0].id, shown[1].size.unwrap().width), (3, id, 4000));
        // The larger one's there now.
        add(&mut shown, vec![copy(3000, 2250)]);
        assert_eq!(shown.len(), 3);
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
