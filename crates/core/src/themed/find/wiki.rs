//! A theme's official art, from wikis about it: any that runs MediaWiki, as
//! Fandom's and most of the others do.

use reqwest::Url;
use serde::Deserialize;

use super::{
    sites::{names, url, Query},
    Candidate, FoundSite,
};
use crate::{
    http::{is_refusal, Http},
    imagesize::ImageSize,
    text::fold,
    themed::wishlist::Theme,
    Error, Result,
};

/// Where a wiki keeps its API, below its address: Wikipedia's way, the wiki's
/// own root, and the two that are left.
const API_PATHS: [&str; 4] = ["/w/api.php", "/api.php", "/wiki/api.php", "/mediawiki/api.php"];

/// With fewer than this many called artwork, any picture of the wish will do.
const FEW: usize = 4;

/// A theme's wikis: those whose API answers, and why any other couldn't be asked.
#[derive(Default)]
pub(super) struct Wikis {
    pub apis: Vec<Url>,
    pub missing: Vec<(String, Error)>,
}

/// `theme`'s wikis. Without any named, Fandom's of the same name, if it has one.
pub(super) async fn wikis(http: &Http, theme: &Theme) -> Wikis {
    let named: Vec<&str> = theme.wiki_addresses().collect();
    let mut wikis = Wikis::default();
    if named.is_empty() {
        let name = fold(theme.search_words()).replace(' ', "");
        if !name.is_empty() {
            let host = format!("{name}.fandom.com");
            match answering(http, &format!("https://{host}/api.php")).await {
                Ok(api) => wikis.apis.extend(api),
                Err(error) => wikis.missing.push((host, error)),
            }
        }
        return wikis;
    }
    for address in named {
        match api_of(http, address).await {
            Ok(Some(api)) => wikis.apis.push(api),
            Ok(None) => {
                let error = Error::Other("it couldn't be read as a wiki".into());
                wikis.missing.push((address.to_owned(), error));
            }
            Err(error) => wikis.missing.push((address.to_owned(), error)),
        }
    }
    wikis
}

/// The API of the wiki at `address`, if there's one. It's an error if the site
/// refuses or can't be reached: then its other addresses aren't tried.
async fn api_of(http: &Http, address: &str) -> Result<Option<Url>> {
    let address = if address.contains("://") {
        address.to_owned()
    } else {
        format!("https://{address}")
    };
    let Ok(page) = Url::parse(&address) else {
        return Ok(None);
    };
    if page.path().ends_with("/api.php") {
        return answering(http, page.as_str()).await;
    }
    // Any page of it will do: `https://zelda.fandom.com/wiki/Main_Page`.
    let root = page.origin().ascii_serialization();
    for path in API_PATHS {
        if let Some(api) = answering(http, &format!("{root}{path}")).await? {
            return Ok(Some(api));
        }
    }
    Ok(None)
}

/// `api`, if a wiki's API answers there.
async fn answering(http: &Http, api: &str) -> Result<Option<Url>> {
    let siteinfo = [("action", "query"), ("meta", "siteinfo"), ("format", "json")];
    let Ok(asked) = url(api, "", &siteinfo) else {
        return Ok(None);
    };
    let answer = match http.search(asked.as_str(), None).await {
        Ok(answer) => answer.unwrap_or_default(),
        // A page that isn't there is an error of any kind on some sites.
        Err(Error::Status { status, .. }) if !is_refusal(status) => return Ok(None),
        Err(error) => return Err(error),
    };
    let is_wiki =
        serde_json::from_str(&answer).is_ok_and(|answer: serde_json::Value| answer.pointer("/query/general").is_some());
    Ok(Url::parse(api).ok().filter(|_| is_wiki))
}

#[derive(Deserialize)]
struct Answer {
    query: Option<Pages>,
}

#[derive(Deserialize)]
struct Pages {
    #[serde(default = "Vec::new")]
    pages: Vec<File>,
}

#[derive(Deserialize)]
struct File {
    title: String,
    #[serde(default)]
    index: u32,
    #[serde(default)]
    imageinfo: Vec<ImageInfo>,
    #[serde(default)]
    categories: Vec<Category>,
}

#[derive(Deserialize)]
struct ImageInfo {
    width: u32,
    height: u32,
    url: String,
    thumburl: Option<String>,
    descriptionurl: Option<String>,
    #[serde(default)]
    mime: String,
}

#[derive(Deserialize)]
struct Category {
    title: String,
}

/// The files of the wiki at `api` that show the wish: artwork first, and
/// screenshots last.
pub(super) async fn search(http: &Http, api: &Url, query: &Query<'_>) -> Result<Vec<Candidate>> {
    let wish = query.wish.replace([':', '"'], " ");
    let mut found = files(http, api, query, &format!("{} artwork", wish.trim())).await?;
    let artworks = found.iter().filter(|(rank, _)| *rank == Rank::Artwork).count();
    if query.needs_more(artworks, FEW) {
        let more = files(http, api, query, wish.trim()).await?;
        for file in more {
            if !found.iter().any(|(_, other)| other.image == file.1.image) {
                found.push(file);
            }
        }
    }
    found.sort_by_key(|(rank, _)| *rank);
    Ok(found.into_iter().map(|(_, candidate)| candidate).collect())
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Rank {
    Artwork,
    Other,
    Screenshot,
}

async fn files(http: &Http, api: &Url, query: &Query<'_>, words: &str) -> Result<Vec<(Rank, Candidate)>> {
    let url = url(
        api.as_str(),
        "",
        &[
            ("action", "query"),
            ("generator", "search"),
            ("gsrnamespace", "6"),
            ("gsrsearch", words),
            ("gsrlimit", "40"),
            ("gsroffset", &(40 * (query.page() - 1)).to_string()),
            ("prop", "imageinfo|categories"),
            ("iiprop", "size|mime|url"),
            ("iiurlwidth", "360"),
            ("cllimit", "max"),
            ("format", "json"),
            ("formatversion", "2"),
        ],
    )?;
    let Some(answer) = http.search(url.as_str(), None).await? else {
        return Ok(Vec::new());
    };
    let mut pages = serde_json::from_str::<Answer>(&answer)?
        .query
        .map(|query| query.pages)
        .unwrap_or_default();
    pages.sort_by_key(|page| page.index);
    Ok(pages
        .into_iter()
        .filter_map(|file| candidate(file, query))
        // Dropped here, so that those left are counted.
        .filter(|(_, art)| art.is_usable(query.theme))
        .collect())
}

fn candidate(file: File, query: &Query) -> Option<(Rank, Candidate)> {
    // `File:OoT Ganondorf Artwork.png`, in the wiki's own language.
    let title = file.title.split_once(':').map_or(file.title.as_str(), |(_, name)| name);
    let title = title.rsplit_once('.').map_or(title, |(name, _)| name).trim();
    let categories: Vec<&str> = file
        .categories
        .iter()
        .map(|category| {
            category
                .title
                .split_once(':')
                .map_or(category.title.as_str(), |(_, name)| name)
        })
        .collect();
    let words = format!("{title} {}", categories.join(" "));
    // It searches the files' descriptions too, which name whoever else is there.
    if !names(&words, query.wish) {
        return None;
    }
    let rank = rank(&words, &query.words())?;
    let info = file.imageinfo.into_iter().next()?;
    if !matches!(info.mime.as_str(), "image/jpeg" | "image/png" | "image/webp") {
        return None;
    }
    Some((
        rank,
        Candidate {
            thumb: info.thumburl.unwrap_or_else(|| info.url.clone()),
            image: original(info.url),
            page: info.descriptionurl,
            title: title.to_owned(),
            size: Some(ImageSize {
                width: info.width,
                height: info.height,
            }),
            official: rank == Rank::Artwork,
            words,
            ..Candidate::on(FoundSite::Wiki)
        },
    ))
}

/// How good a picture a file called and filed under `words` is likely to be;
/// `None` for what's never a card's art, unless it's what's looked for: the
/// `wish` may be for a map.
fn rank(words: &str, wish: &str) -> Option<Rank> {
    let (words, wish) = (fold(words), fold(wish));
    let wish: Vec<&str> = wish.split(' ').collect();
    let words: Vec<&str> = words.split(' ').filter(|word| !wish.contains(word)).collect();
    let any = |of: &[&str]| words.iter().any(|word| of.contains(word));
    if any(&[
        "sprite",
        "sprites",
        "icon",
        "icons",
        "map",
        "maps",
        "logo",
        "logos",
        "model",
        "models",
        "symbol",
        "symbols",
        "printable",
        // Other games' cards of it, and Magic's.
        "card",
        "cards",
        "tcg",
        "mtg",
        "amiibo",
        "figurine",
        "comic",
        "manga",
        "gif",
    ]) {
        None
    } else if any(&["screenshot", "screenshots", "screencap", "screencaps"]) {
        Some(Rank::Screenshot)
    } else if any(&["fan", "fans", "fanart", "fanarts"]) {
        // Some wikis keep it too, and it isn't official.
        Some(Rank::Other)
    } else if any(&[
        "artwork",
        "artworks",
        "art",
        "illustration",
        "illustrations",
        "render",
        "renders",
        "promotional",
        "poster",
        "concept",
    ]) {
        Some(Rank::Artwork)
    } else {
        Some(Rank::Other)
    }
}

/// Fandom serves a smaller, recompressed copy unless asked for the file itself.
fn original(image: String) -> String {
    match Url::parse(&image) {
        Ok(mut url) if url.host_str() == Some("static.wikia.nocookie.net") => {
            url.query_pairs_mut().append_pair("format", "original");
            url.into()
        }
        _ => image,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ranks_artwork_over_screenshots_and_leaves_out_sprites() {
        let rank = |words| rank(words, "Death Mountain");
        assert_eq!(rank("OoT Ganondorf Artwork Copyrighted images"), Some(Rank::Artwork));
        assert_eq!(rank("Ganondorf by Jane Fan art"), Some(Rank::Other));
        assert_eq!(rank("HW Ganon The Wind Waker Concept Artwork"), Some(Rank::Artwork));
        assert_eq!(rank("CoH Death Mountain"), Some(Rank::Other));
        assert_eq!(
            rank("Death Mountain Ocarina of Time Screenshots"),
            Some(Rank::Screenshot)
        );
        assert_eq!(rank("OoA Happy Mask Salesman Sprite 2"), None);
        assert_eq!(rank("Death Mountain Map"), None);
        assert_eq!(rank("MTG Buster Sword Magic cards"), None);
        // Not "art".
        assert_eq!(rank("Darts Party"), Some(Rank::Other));
    }

    #[test]
    fn finds_a_map_when_its_a_map_thats_wanted() {
        assert_eq!(rank("Dungeon Map Artwork", "Dungeon Map"), Some(Rank::Artwork));
        assert_eq!(rank("Dungeon Map", "Dungeon Map"), Some(Rank::Other));
        assert_eq!(rank("Dungeon Map Sprite", "Dungeon Map"), None);
    }

    #[test]
    fn asks_fandom_for_the_file_itself() {
        assert_eq!(
            original("https://static.wikia.nocookie.net/a/b.png/revision/latest?cb=1".into()),
            "https://static.wikia.nocookie.net/a/b.png/revision/latest?cb=1&format=original"
        );
        assert_eq!(
            original("https://cdn.wikimg.net/a.png".into()),
            "https://cdn.wikimg.net/a.png"
        );
    }
}
