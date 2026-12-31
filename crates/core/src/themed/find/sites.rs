//! How each art site is searched, and what its answer says of each picture.

use std::{collections::HashSet, sync::LazyLock};

use regex::Regex;
use reqwest::Url;
use serde::{Deserialize, Deserializer};

use super::{Candidate, FoundSite, PER_SITE};
use crate::{
    http::{is_refusal, Http},
    imagesize::ImageSize,
    text::{decode_entities, fold, strip_tags},
    themed::{
        save::ArtShape,
        search::{on_wallhaven, quoted, tag, with_theme},
        wishlist::{Theme, WishKind},
    },
    Error, Result,
};

/// What to look for.
#[derive(Debug, Clone, Copy)]
pub(super) struct Query<'a> {
    /// `Goron Mask`.
    pub wish: &'a str,
    pub kind: Option<WishKind>,
    pub theme: &'a Theme,
    /// Which page of each site's answers to look on for more than its best few,
    /// from 1.
    pub more: Option<u32>,
    /// Whether what isn't safe for work may be found.
    pub nsfw: bool,
}

impl Query<'_> {
    /// The wish and the theme, for a site that searches text.
    pub fn words(&self) -> String {
        with_theme(self.wish.trim(), self.theme.search_words())
    }

    pub fn page(&self) -> u32 {
        self.more.unwrap_or(1)
    }

    /// Whether to ask a site in another way, when it has given `found` so far and
    /// `enough` would do.
    pub fn needs_more(&self, found: usize, enough: usize) -> bool {
        self.more.is_some() || found < enough
    }

    /// Whether it's of a thing or a place, which most pictures tagged with it
    /// only have in someone's hands, or behind them.
    fn is_of_nobody(&self) -> bool {
        matches!(self.kind, Some(WishKind::Item | WishKind::Location))
    }
}

/// With fewer than this many from its first search, a site is asked again in
/// other words.
const FEW: usize = 4;

pub(super) fn url(base: &str, path: &str, query: &[(&str, &str)]) -> Result<Url> {
    let base = format!("{}{path}", base.trim_end_matches('/'));
    let mut url = Url::parse(&base).map_err(|e| Error::Invalid {
        url: base,
        reason: e.to_string(),
    })?;
    url.query_pairs_mut().extend_pairs(query);
    Ok(url)
}

/// The year a date starts with.
fn year(date: &str) -> Option<u16> {
    date.get(..4)?.parse().ok()
}

/// Whether the title or tags of a picture say it's generated. A name with "ai"
/// in it doesn't match, and nor does an artist who says theirs isn't.
fn is_generated(text: &str) -> bool {
    static GENERATED: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
            r"(?i)\b(ai[ _-]?(art|artwork|generated|assisted|image|images|illustration|artist)|made (with|by) ai|generative ai|midjourney|stable[ _-]?diffusion|novelai|dall[ _-]?e|sdxl|niji ?journey|comfyui)\b",
        )
        .expect("a valid pattern")
    });
    GENERATED
        .find_iter(text)
        .any(|found| !is_denied(&text[..found.start()]))
}

/// Whether what's said after `before` is said not to be so: `this is NOT …`,
/// `I don't consent to …`.
fn is_denied(before: &str) -> bool {
    // As far back as the sentence goes.
    let sentence = before.rsplit(['.', '!', '?', '\n']).next().unwrap_or_default();
    // An apostrophe of any kind is dropped: `dont`.
    fold(sentence).rsplit(' ').take(6).any(|word| {
        matches!(
            word,
            "no" | "not"
                | "non"
                | "anti"
                | "never"
                | "without"
                | "against"
                | "stop"
                | "hate"
                | "dont"
                | "doesnt"
                | "didnt"
                | "isnt"
                | "arent"
                | "wasnt"
                | "cannot"
                | "cant"
                | "zero"
        )
    })
}

/// Where there's nothing but generated pictures.
const GENERATORS: [&str; 12] = [
    "civitai.com",
    "craiyon.com",
    "deepai.org",
    "leonardo.ai",
    "lexica.art",
    "midjourney.com",
    "nightcafe.studio",
    "openart.ai",
    "pixai.art",
    "playground.com",
    "seaart.ai",
    "tensor.art",
];

fn is_generators(address: &str) -> bool {
    Url::parse(address).is_ok_and(|url| {
        let host = url.host_str().unwrap_or_default();
        GENERATORS.iter().any(|site| {
            host.strip_suffix(site)
                .is_some_and(|rest| rest.is_empty() || rest.ends_with('.'))
        })
    })
}

// --- Danbooru and Safebooru.org -------------------------------------------------

/// Tags of what no card's art should be.
const NOT_ART: [&str; 22] = [
    "ai-generated",
    "ai-assisted",
    "comic",
    "4koma",
    "animated",
    "animated_gif",
    "video",
    "cosplay",
    "photo_(medium)",
    "meme",
    "multiple_views",
    "multiple_4koma",
    "reference_sheet",
    "character_sheet",
    "screencap",
    "game_screenshot",
    "text_focus",
    "speech_bubble",
    "collage",
    "unfinished",
    "lowres",
    "pixel_art",
];

/// Tags of what a site can rate as safe that the user may not want to see.
const SUGGESTIVE: [&str; 3] = ["swimsuit", "bikini", "underwear"];

/// Tags of what sexualises the young, which is never found, whatever the user allows.
const NEVER: [&str; 3] = ["loli", "shota", "toddlercon"];

/// Tags of the young, as is any that begins `young_`: `young_link`. They're only
/// found in pictures rated for everyone with nothing suggestive in them. What's
/// said in words is seen to by [`young`](crate::themed::young).
const YOUNG: [&str; 5] = ["child", "aged_down", "baby", "toddler", "kindergarten_uniform"];

/// Whether a picture with `tags` is left out of `query`'s answers. `is_general` is
/// whether the site rates it as for everyone.
fn is_left_out(tags: &HashSet<&str>, is_general: bool, query: &Query) -> bool {
    let has_any = |of: &[&str]| of.iter().any(|tag| tags.contains(tag));
    let is_young = || has_any(&YOUNG) || tags.iter().any(|tag| tag.starts_with("young_"));
    let is_suggestive = has_any(&SUGGESTIVE);
    has_any(&NOT_ART)
        || has_any(&NEVER)
        || (is_suggestive && !query.nsfw)
        || ((is_suggestive || !is_general) && is_young())
}

/// Tags of what makes a poorer card.
const POORER: [&str; 6] = [
    "monochrome",
    "greyscale",
    "lineart",
    "sketch",
    "chibi",
    "white_background",
];

/// How well a picture with `tags` suits `query`, given the `score` the site's
/// users gave it.
fn suits(tags: &HashSet<&str>, score: i32, query: &Query) -> f32 {
    let has = |tag: &str| tags.contains(tag);
    let wish = tag(query.wish);
    // `goron_mask`, or `goron_mask_(zelda)`.
    let named = tags.iter().any(|tag| {
        tag.strip_prefix(wish.as_str())
            .is_some_and(|rest| rest.is_empty() || rest.starts_with("_("))
    });
    let kind = match query.kind {
        Some(WishKind::Character | WishKind::Creature) => has("solo"),
        Some(WishKind::Item) => has("no_humans") || has("still_life"),
        Some(WishKind::Location) => has("scenery") || has("landscape") || has("no_humans"),
        Some(WishKind::Event) | None => false,
    };
    // Pictures of people are liked far more than those of the thing alone.
    let bonus = match query.kind {
        Some(WishKind::Item | WishKind::Location) => 3.0,
        _ => 1.5,
    };
    let poorer = POORER.iter().filter(|tag| has(tag)).count();
    (score.max(0) as f32).ln_1p() + if named { 2.0 } else { 0.0 } + if kind { bonus } else { 0.0 } - 1.5 * poorer as f32
}

/// Sorts what was found by how well it suits, best first.
fn by_suiting(mut found: Vec<(f32, Candidate)>) -> Vec<Candidate> {
    found.sort_by(|(a, _), (b, _)| b.total_cmp(a));
    found.into_iter().map(|(_, candidate)| candidate).collect()
}

/// The page a booru's picture was taken from: the artist's own, unless all it
/// names is an image file.
fn original_page(source: &str, pixiv_id: Option<u64>) -> Option<String> {
    static PIXIV_IMAGE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"pximg\.net/.*/(\d+)_[^/]*$").expect("a valid pattern"));
    let pixiv = pixiv_id.map(|id| id.to_string()).or_else(|| {
        let id = PIXIV_IMAGE.captures(source)?.get(1)?;
        Some(id.as_str().to_owned())
    });
    if let Some(id) = pixiv {
        return Some(format!("https://www.pixiv.net/artworks/{id}"));
    }
    let url = Url::parse(source).ok()?;
    let name = url.path().rsplit('/').next().unwrap_or_default().to_lowercase();
    let is_file = [".jpg", ".jpeg", ".png", ".webp", ".gif", ":orig"]
        .iter()
        .any(|end| name.ends_with(end));
    (matches!(url.scheme(), "http" | "https") && url.host().is_some() && !is_file).then(|| source.to_owned())
}

/// A tag's name for a person: `jane_doe_(artist)` is `jane doe`.
fn person(tag: &str) -> String {
    let name = tag.split_once("_(").map_or(tag, |(name, _)| name);
    name.replace('_', " ")
}

#[derive(Deserialize)]
struct DanbooruPost {
    /// Missing when the artist asked for the post to be hidden.
    id: Option<u64>,
    #[serde(default)]
    created_at: String,
    #[serde(default)]
    score: i32,
    /// `g` is for everyone; `s`, `q` and `e` are less and less so.
    #[serde(default)]
    rating: String,
    #[serde(default, deserialize_with = "or_default")]
    source: String,
    pixiv_id: Option<u64>,
    md5: Option<String>,
    file_url: Option<String>,
    #[serde(default)]
    file_ext: String,
    image_width: u32,
    image_height: u32,
    #[serde(default)]
    tag_string: String,
    #[serde(default)]
    tag_string_artist: String,
    #[serde(default)]
    tag_string_character: String,
    #[serde(default)]
    tag_string_copyright: String,
    media_asset: Option<MediaAsset>,
}

#[derive(Deserialize)]
struct MediaAsset {
    #[serde(default)]
    variants: Vec<Variant>,
}

#[derive(Deserialize)]
struct Variant {
    #[serde(rename = "type")]
    kind: String,
    url: String,
}

/// What a site has given so far, asked in one way after another.
#[derive(Default)]
struct Answers {
    found: Vec<(f32, Candidate)>,
    error: Option<Error>,
}

impl Answers {
    /// Adds what's new in `answer`. `false` if the site refused, and shouldn't be
    /// asked in another way either.
    fn take(&mut self, answer: Result<Vec<(f32, Candidate)>>) -> bool {
        match answer {
            Ok(more) => {
                for post in more {
                    if !self.found.iter().any(|(_, other)| other.image == post.1.image) {
                        self.found.push(post);
                    }
                }
                true
            }
            Err(error) => {
                let refused = matches!(&error, Error::Status { status, .. } if is_refusal(*status));
                self.error = Some(error);
                !refused
            }
        }
    }

    /// The best first. What went wrong only matters if there's nothing.
    fn best(self) -> Result<Vec<Candidate>> {
        match self.error {
            Some(error) if self.found.is_empty() => Err(error),
            _ => Ok(by_suiting(self.found)),
        }
    }
}

/// A visitor may search for two tags, and `rating:` isn't counted.
pub(super) async fn danbooru(http: &Http, query: &Query<'_>) -> Result<Vec<Candidate>> {
    let theme = match tag(query.theme.search_words()) {
        theme if theme.is_empty() => "-ai-generated".to_owned(),
        theme => format!("*{theme}*"),
    };
    let wish = tag(query.wish);
    let mut answers = Answers::default();
    if query.is_of_nobody() {
        let mut alone = danbooru_posts(http, query, &format!("*{wish}* no_humans")).await;
        if let Ok(alone) = &mut alone {
            // That's two tags already, so the theme is looked for in what came back.
            let theme = tag(query.theme.search_words());
            alone.retain(|(_, art)| has_tag_with(&art.words, &theme));
        }
        if !answers.take(alone) {
            return answers.best();
        }
    }
    if query.needs_more(answers.found.len(), PER_SITE) {
        let tagged = danbooru_posts(http, query, &format!("*{wish}* {theme}")).await;
        if !answers.take(tagged) {
            return answers.best();
        }
    }
    if query.needs_more(answers.found.len(), FEW) {
        // A place or an item often has no tag, but its artist names it.
        let wish = query.wish.replace(['"', '*'], "");
        let named = danbooru_posts(http, query, &format!("commentary:\"{}\" {theme}", wish.trim())).await;
        answers.take(named);
    }
    answers.best()
}

/// Whether `words`, tags with spaces for their underscores, have `tag` in them.
fn has_tag_with(words: &str, tag: &str) -> bool {
    words.contains(&tag.replace('_', " "))
}

async fn danbooru_posts(http: &Http, query: &Query<'_>, tags: &str) -> Result<Vec<(f32, Candidate)>> {
    let endpoints = http.endpoints();
    let (base, mut tags) = if query.nsfw {
        (&endpoints.danbooru_nsfw, tags.to_owned())
    } else {
        (&endpoints.danbooru, format!("{tags} rating:g"))
    };
    if let Some(shape) = query.theme.shape {
        // Like the rating, it isn't counted as a tag.
        tags += &format!(" ratio:{:.2}..{:.2}", shape.aspects().start(), shape.aspects().end());
    }
    let page = query.page().to_string();
    let url = url(
        base,
        "/posts.json",
        &[("limit", "200"), ("page", &page), ("tags", &tags)],
    )?;
    let Some(answer) = http.search(url.as_str(), None).await? else {
        return Ok(Vec::new());
    };
    let posts: Vec<DanbooruPost> = serde_json::from_str(&answer)?;
    Ok(posts
        .into_iter()
        .filter_map(|post| {
            let tags: HashSet<&str> = post.tag_string.split(' ').collect();
            if is_left_out(&tags, post.rating == "g", query) || !is_picture(&post.file_ext) {
                return None;
            }
            // A crowd from every game isn't this deck's.
            let theme = tag(query.theme.search_words());
            let strangers = post
                .tag_string_copyright
                .split(' ')
                .filter(|tag| !theme.is_empty() && !tag.is_empty() && !tag.contains(&theme))
                .count();
            let suits = suits(&tags, post.score, query) - strangers as f32;
            let official = tags.contains("official_art");
            let thumb = post
                .media_asset
                .and_then(|asset| asset.variants.into_iter().find(|variant| variant.kind == "360x360"))?
                .url;
            let candidate = Candidate {
                image: post.file_url?,
                thumb,
                page: original_page(&post.source, post.pixiv_id).or_else(|| Some(format!("{base}/posts/{}", post.id?))),
                title: post
                    .tag_string_character
                    .split(' ')
                    .take(3)
                    .map(person)
                    .collect::<Vec<_>>()
                    .join(", "),
                artist: post
                    .tag_string_artist
                    .split_whitespace()
                    .filter(|tag| *tag != "banned_artist")
                    .map(person)
                    .collect::<Vec<_>>()
                    .join(", "),
                size: Some(ImageSize {
                    width: post.image_width,
                    height: post.image_height,
                }),
                official,
                year: year(&post.created_at),
                words: post.tag_string.replace('_', " "),
                md5: post.md5,
                maybe_adult: post.rating != "g",
                ..Candidate::on(FoundSite::Danbooru)
            };
            // Dropped here, so that those left are counted.
            candidate.is_usable(query.theme).then_some((suits, candidate))
        })
        .collect())
}

fn is_picture(extension: &str) -> bool {
    matches!(extension, "jpg" | "jpeg" | "png" | "webp")
}

#[derive(Deserialize)]
struct SafebooruPost {
    id: u64,
    #[serde(default)]
    created_at: String,
    #[serde(default, deserialize_with = "or_default")]
    score: i32,
    #[serde(default)]
    rating: String,
    width: u32,
    height: u32,
    hash: Option<String>,
    #[serde(default)]
    image: String,
    #[serde(default, deserialize_with = "or_default")]
    source: String,
    #[serde(default)]
    tags: String,
    file_url: String,
    preview_url: String,
    sample_url: Option<String>,
}

/// `null`, which this API gives for a score nobody has voted on, is 0.
fn or_default<'de, D: Deserializer<'de>, T: Default + Deserialize<'de>>(
    deserializer: D,
) -> std::result::Result<T, D::Error> {
    Ok(Option::deserialize(deserializer)?.unwrap_or_default())
}

/// A star here only works at the end of a tag, so the theme's word is looked
/// for in what comes back.
pub(super) async fn safebooru(http: &Http, query: &Query<'_>) -> Result<Vec<Candidate>> {
    let mut answers = Answers::default();
    if query.is_of_nobody() && !answers.take(safebooru_posts(http, query, "no_humans ").await) {
        return answers.best();
    }
    if query.needs_more(answers.found.len(), PER_SITE) {
        answers.take(safebooru_posts(http, query, "").await);
    }
    answers.best()
}

async fn safebooru_posts(http: &Http, query: &Query<'_>, also: &str) -> Result<Vec<(f32, Candidate)>> {
    let base = &http.endpoints().safebooru;
    let wish = tag(query.wish);
    let rating = if query.nsfw { "" } else { "rating:general " };
    let tags = format!("{wish}* {also}{rating}sort:score:desc -ai-generated");
    let url = url(
        base,
        "/index.php",
        &[
            ("page", "dapi"),
            ("s", "post"),
            ("q", "index"),
            ("json", "1"),
            ("limit", "200"),
            ("pid", &(query.page() - 1).to_string()),
            ("tags", &tags),
        ],
    )?;
    let Some(answer) = http
        .search(url.as_str(), None)
        .await?
        .filter(|answer| !answer.trim().is_empty())
    else {
        // Nothing, rather than an empty list.
        return Ok(Vec::new());
    };
    let posts: Vec<SafebooruPost> = serde_json::from_str(&answer)?;
    let theme = tag(query.theme.search_words());
    Ok(posts
        .into_iter()
        .filter_map(|post| {
            let text = decode_entities(&post.tags);
            let tags: HashSet<&str> = text.split_whitespace().collect();
            let extension = post.image.rsplit('.').next().unwrap_or_default().to_lowercase();
            if is_left_out(&tags, post.rating == "general", query)
                || !is_picture(&extension)
                || !tags.iter().any(|tag| tag.starts_with(&wish))
                || !tags.iter().any(|tag| tag.contains(&theme))
            {
                return None;
            }
            let suits = suits(&tags, post.score, query);
            let candidate = Candidate {
                image: post.file_url,
                thumb: post
                    .sample_url
                    .filter(|url| !url.is_empty())
                    .unwrap_or(post.preview_url),
                page: original_page(&post.source, None)
                    .or_else(|| Some(format!("{base}/index.php?page=post&s=view&id={}", post.id))),
                size: Some(ImageSize {
                    width: post.width,
                    height: post.height,
                }),
                official: tags.contains("official_art"),
                // `Wed Dec 30 05:30:14 +0100 2026`.
                year: post.created_at.rsplit(' ').next().and_then(year),
                words: text.replace('_', " "),
                md5: post.hash,
                maybe_adult: post.rating != "general",
                ..Candidate::on(FoundSite::Safebooru)
            };
            // Dropped here, so that those left are counted.
            candidate.is_usable(query.theme).then_some((suits, candidate))
        })
        .collect())
}

// --- Wallhaven ------------------------------------------------------------------

#[derive(Deserialize)]
struct Data<T> {
    #[serde(default = "Vec::new")]
    data: Vec<T>,
}

#[derive(Deserialize)]
struct Wallpaper {
    url: String,
    #[serde(default)]
    source: String,
    dimension_x: u32,
    dimension_y: u32,
    #[serde(default)]
    created_at: String,
    path: String,
    thumbs: Thumbs,
}

#[derive(Deserialize)]
struct Thumbs {
    original: String,
}

/// It takes no generated images.
pub(super) async fn wallhaven(http: &Http, query: &Query<'_>) -> Result<Vec<Candidate>> {
    let without: String = query
        .theme
        .left_out()
        .map(|word| format!(" -{}", quoted(word)))
        .collect();
    let words = query.words();
    let (nsfw, never) = on_wallhaven(&words, query.nsfw);
    let words = format!("{words}{without}{never}");
    let page = query.page().to_string();
    let mut asked = vec![
        ("q", words.as_str()),
        ("categories", "110"),
        // Safe for work, and what's nearly so: the rest needs a key.
        ("purity", if nsfw { "110" } else { "100" }),
        ("sorting", "relevance"),
        ("atleast", "1000x700"),
        ("page", &page),
    ];
    match query.theme.shape {
        Some(ArtShape::Wide) => asked.push(("ratios", "landscape")),
        Some(ArtShape::Tall) => asked.push(("ratios", "portrait")),
        // It has no word for one that's nearly square.
        Some(ArtShape::Square) | None => {}
    }
    let url = url(&http.endpoints().wallhaven, "/api/v1/search", &asked)?;
    let Some(answer) = http.search(url.as_str(), None).await? else {
        return Ok(Vec::new());
    };
    let Data { data }: Data<Wallpaper> = serde_json::from_str(&answer)?;
    Ok(data
        .into_iter()
        .map(|wallpaper| Candidate {
            image: wallpaper.path,
            thumb: wallpaper.thumbs.original,
            page: original_page(&wallpaper.source, None).or(Some(wallpaper.url)),
            size: Some(ImageSize {
                width: wallpaper.dimension_x,
                height: wallpaper.dimension_y,
            }),
            year: year(&wallpaper.created_at),
            ..Candidate::on(FoundSite::Wallhaven)
        })
        .collect())
}

// --- DeviantArt -------------------------------------------------------------------

/// The year generated pictures began to fill the site.
const FIRST_GENERATED: u16 = 2022;

/// Its search as a feed. The pictures are what its pages show, not the size the
/// artist uploaded.
pub(super) async fn deviantart(http: &Http, query: &Query<'_>) -> Result<Vec<Candidate>> {
    let url = url(
        &http.endpoints().deviantart,
        "/rss.xml",
        &[
            ("type", "deviation"),
            ("q", &query.words()),
            ("offset", &(60 * (query.page() - 1)).to_string()),
        ],
    )?;
    let mut found = http
        .search(url.as_str(), None)
        .await?
        .map(|feed| deviations(&feed, query))
        .unwrap_or_default();
    // Many of the newer ones are generated, whether they say so or not.
    found.sort_by_key(|art| art.maybe_generated);
    Ok(found)
}

fn deviations(feed: &str, query: &Query) -> Vec<Candidate> {
    static ITEM: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?s)<item>(.*?)</item>").expect("a valid pattern"));
    ITEM.captures_iter(feed)
        .filter_map(|item| deviation(item.get(1)?.as_str(), query))
        .collect()
}

fn deviation(item: &str, query: &Query) -> Option<Candidate> {
    static YEAR: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\b(20\d\d)\b").expect("a valid pattern"));
    // What's between the first `<name …>` and its end.
    let text = |name: &str| {
        let rest = &item[item.find(&format!("<{name}"))?..];
        let rest = &rest[rest.find('>')? + 1..];
        Some(rest[..rest.find(&format!("</{name}>"))?].trim())
    };
    let element = |name: &str| {
        let rest = &item[item.rfind(&format!("<{name} "))?..];
        Some(&rest[..rest.find('>')?])
    };
    let attribute = |element: &str, name: &str| {
        let rest = &element[element.find(&format!(" {name}=\""))? + name.len() + 3..];
        Some(decode_entities(&rest[..rest.find('"')?]))
    };
    let content = element("media:content")?;
    let image = attribute(content, "url")?;
    let title = strip_tags(text("title")?);
    let about = strip_tags(&decode_entities(text("media:description").unwrap_or_default()));
    let words = format!("{title} {} {about}", text("media:keywords").unwrap_or_default());
    let is_safe = text("media:rating") == Some("nonadult");
    // Much of what's for grown-ups, and all that's for those who pay, comes blurred.
    if !(is_safe || query.nsfw) || image.contains(",blur_") || is_generated(&words) {
        return None;
    }
    // It searches loosely, and fills up with other pictures of the theme.
    if !names(&words, query.wish) {
        return None;
    }
    let number = |name: &str| attribute(content, name)?.parse().ok();
    let year = text("pubDate").and_then(|date| YEAR.captures(date)?.get(1)?.as_str().parse().ok());
    Some(Candidate {
        image,
        // The largest is last.
        thumb: attribute(element("media:thumbnail")?, "url")?,
        page: text("link").map(decode_entities),
        title,
        artist: text("media:credit").map(strip_tags).unwrap_or_default(),
        size: number("width")
            .zip(number("height"))
            .map(|(width, height)| ImageSize { width, height }),
        larger_on_page: true,
        maybe_adult: !is_safe,
        year,
        maybe_generated: year.map_or(true, |year| year >= FIRST_GENERATED),
        words,
        ..Candidate::on(FoundSite::Deviantart)
    })
}

/// Whether `text` has every word of `wish`, in any order and form of letters.
pub(super) fn names(text: &str, wish: &str) -> bool {
    let text = fold(text);
    fold(wish)
        .split(' ')
        .filter(|word| !matches!(*word, "the" | "of" | "a" | "and" | "s"))
        .all(|word| text.contains(word))
}

// --- Bluesky ----------------------------------------------------------------------

#[derive(Deserialize)]
struct Posts {
    #[serde(default = "Vec::new")]
    posts: Vec<Post>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Post {
    uri: String,
    author: Author,
    record: Record,
    embed: Option<Embed>,
    /// What moderators, or the poster, warn of: nudity, violence, spoilers.
    #[serde(default)]
    labels: Vec<Label>,
    #[serde(default)]
    indexed_at: String,
}

#[derive(Deserialize)]
struct Author {
    handle: String,
    #[serde(default)]
    labels: Vec<Label>,
}

#[derive(Deserialize)]
struct Label {
    #[serde(default)]
    val: String,
}

impl Label {
    /// Whether it only says that a picture isn't safe for work. Others say it's
    /// spam, or that whoever posted it doesn't want it shown to visitors.
    fn is_nsfw(&self) -> bool {
        matches!(
            self.val.as_str(),
            "porn" | "sexual" | "sexual-figurative" | "nudity" | "graphic-media" | "gore"
        )
    }
}

#[derive(Deserialize)]
struct Record {
    #[serde(default)]
    text: String,
}

#[derive(Deserialize)]
struct Embed {
    #[serde(default = "Vec::new")]
    images: Vec<EmbedImage>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct EmbedImage {
    thumb: String,
    fullsize: String,
    #[serde(default)]
    alt: String,
    aspect_ratio: Option<ImageSize>,
}

/// Only for a user who allows what isn't safe for work: all that says what is is
/// the poster, or a moderator after the fact. The poster is credited, who's nearly
/// always the artist when they say it's fan art.
pub(super) async fn bluesky(http: &Http, query: &Query<'_>) -> Result<Vec<Candidate>> {
    let words = format!("{} fanart", query.words());
    // Only someone signed in gets a second page. The newest are mostly others.
    let (limit, sort) = match query.more {
        None => ("40", "top"),
        Some(1) => ("100", "top"),
        Some(2) => ("100", "latest"),
        Some(_) => return Ok(Vec::new()),
    };
    let url = url(
        &http.endpoints().bluesky,
        "/xrpc/app.bsky.feed.searchPosts",
        &[("q", &words), ("limit", limit), ("sort", sort)],
    )?;
    let Some(answer) = http.search(url.as_str(), None).await? else {
        return Ok(Vec::new());
    };
    let Posts { posts } = serde_json::from_str(&answer)?;
    Ok(posts
        .into_iter()
        .filter(|post| post.labels.iter().chain(&post.author.labels).all(Label::is_nsfw))
        .filter_map(|post| {
            let page = post
                .uri
                .rsplit('/')
                .next()
                .map(|key| format!("https://bsky.app/profile/{}/post/{key}", post.author.handle));
            let year = year(&post.indexed_at);
            let images = post.embed.map(|embed| embed.images).unwrap_or_default();
            // More are other views of it, or steps on the way.
            let words = |alt: &str| format!("{} {alt}", post.record.text);
            let image = images
                .into_iter()
                .next()
                .filter(|image| names(&words(&image.alt), query.wish) && !is_generated(&words(&image.alt)));
            image.map(|image| Candidate {
                image: image.fullsize,
                thumb: image.thumb,
                page,
                title: post
                    .record
                    .text
                    .lines()
                    .next()
                    .unwrap_or_default()
                    .chars()
                    .take(80)
                    .collect(),
                artist: post.author.handle.clone(),
                // The picture's size, where it was posted from an app that says
                // so; otherwise only its shape, such as 4 by 3.
                size: image.aspect_ratio.filter(|size| size.width.max(size.height) > 100),
                aspect: image.aspect_ratio.map(ImageSize::aspect),
                year,
                words: words(&image.alt),
                maybe_adult: true,
                ..Candidate::on(FoundSite::Bluesky)
            })
        })
        .collect())
}

// --- The web --------------------------------------------------------------------------

#[derive(Deserialize)]
struct WebImages {
    #[serde(default = "Vec::new")]
    results: Vec<WebImage>,
}

#[derive(Deserialize)]
struct WebImage {
    #[serde(default)]
    title: String,
    url: Option<String>,
    thumbnail: Option<WebThumbnail>,
    properties: Option<WebProperties>,
}

#[derive(Deserialize)]
struct WebThumbnail {
    src: Option<String>,
}

#[derive(Deserialize)]
struct WebProperties {
    url: Option<String>,
    width: Option<u32>,
    height: Option<u32>,
}

/// Brave's image search, with the user's own `key`. Its terms don't allow
/// keeping results: only what's picked stays once the app closes.
pub(super) async fn web(http: &Http, query: &Query<'_>, key: &str) -> Result<Vec<Candidate>> {
    let words = format!("{} art", query.words());
    // All it gives, for as much as the first few cost.
    let count = match query.more {
        None => "50",
        Some(1) => "200",
        Some(_) => return Ok(Vec::new()),
    };
    let url = url(
        &http.endpoints().brave,
        "/res/v1/images/search",
        &[
            ("q", words.as_str()),
            ("count", count),
            ("safesearch", if query.nsfw { "off" } else { "strict" }),
        ],
    )?;
    let Some(answer) = http.search(url.as_str(), Some(("X-Subscription-Token", key))).await? else {
        return Ok(Vec::new());
    };
    let WebImages { results } = serde_json::from_str(&answer)?;
    Ok(results
        .into_iter()
        .filter(|result| {
            let made_at = [
                &result.url,
                &result.properties.as_ref().and_then(|image| image.url.clone()),
            ];
            !is_generated(&result.title) && !made_at.into_iter().flatten().any(|address| is_generators(address))
        })
        .filter_map(|result| {
            let properties = result.properties?;
            Some(Candidate {
                image: properties.url?,
                thumb: result.thumbnail?.src?,
                referer: result.url.clone(),
                page: result.url,
                words: result.title.clone(),
                title: result.title,
                size: properties
                    .width
                    .zip(properties.height)
                    .map(|(width, height)| ImageSize { width, height }),
                maybe_adult: query.nsfw,
                ..Candidate::on(FoundSite::Web)
            })
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn zelda() -> Theme {
        Theme {
            search: "zelda".into(),
            ..Theme::default()
        }
    }

    #[test]
    fn finds_the_artists_page_behind_a_booru_post() {
        let page = |source, id| original_page(source, id);
        assert_eq!(
            page(
                "https://i.pximg.net/img-original/img/2024/05/29/05/18/35/119147037_p27.jpg",
                None
            )
            .as_deref(),
            Some("https://www.pixiv.net/artworks/119147037")
        );
        assert_eq!(
            page("whatever", Some(12)).as_deref(),
            Some("https://www.pixiv.net/artworks/12")
        );
        assert_eq!(
            page("https://x.com/jane/status/1", None).as_deref(),
            Some("https://x.com/jane/status/1")
        );
        // Somewhere to see it, but nowhere to say who made it.
        assert_eq!(page("https://pbs.twimg.com/media/abc.jpg:orig", None), None);
        assert_eq!(page("https://cdn.example.com/a.PNG?1", None), None);
        assert_eq!(page("a book", None), None);
    }

    #[test]
    fn prefers_what_the_wish_is_a_picture_of() {
        let theme = zelda();
        let query = |kind| Query {
            wish: "Goron Mask",
            kind,
            theme: &theme,
            more: None,
            nsfw: false,
        };
        let suits = |tags: &str, score, kind| suits(&tags.split(' ').collect(), score, &query(kind));
        assert!(suits("goron_mask_(zelda)", 5, None) > suits("link holding_mask", 5, None));
        assert!(suits("goron_mask", 5, None) > suits("goron_mask sketch", 5, None));
        let item = Some(WishKind::Item);
        assert!(suits("goron_mask no_humans", 5, item) > suits("goron_mask solo", 5, item));
        assert!(suits("goron_mask", 100, None) > suits("goron_mask", 1, None));
    }

    #[test]
    fn tells_generated_art_by_what_its_said_to_be() {
        for text in [
            "Link, AI art",
            "made with AI",
            "#aiart zelda",
            "Midjourney v6",
            "ai_generated",
            "Not for sale. AI generated",
            "This is not my best, but no hard feelings: it is a picture of Link made with AI",
        ] {
            assert!(is_generated(text), "{text}");
        }
        for text in [
            "Aid from the sages",
            "Kairi and Saix",
            "Ai Yazawa's Link",
            "Rain art",
            "This is NOT AI art!",
            "No AI-generated content here",
            "I don\u{2019}t consent to my work in AI image generators",
        ] {
            assert!(!is_generated(text), "{text}");
        }
        assert!(is_generators("https://image.civitai.com/a.jpg"));
        assert!(!is_generators("https://notcivitai.com/a.jpg"));
    }

    #[test]
    fn reads_deviantarts_feed() {
        let theme = zelda();
        let query = Query {
            wish: "Death Mountain",
            kind: None,
            theme: &theme,
            more: None,
            nsfw: false,
        };
        let item = |title: &str, rating: &str, image: &str| {
            format!(
                r#"<item>
                    <title>{title}</title>
                    <link>https://www.deviantart.com/jane/art/Death-Mountain-1</link>
                    <pubDate>Sun, 15 Nov 2015 02:16:56 PST</pubDate>
                    <media:title type="plain">{title}</media:title>
                    <media:keywords></media:keywords>
                    <media:rating>{rating}</media:rating>
                    <media:credit role="author" scheme="urn:ebu">Jane&#039;s-Art</media:credit>
                    <media:credit role="author" scheme="urn:ebu">https://a.deviantart.net/j.jpg</media:credit>
                    <media:thumbnail url="https://x/150.jpg?a=1&amp;b=2" height="84" width="150"/>
                    <media:thumbnail url="https://x/300.jpg?a=1&amp;b=2" height="168" width="300"/>
                    <media:content url="{image}" height="670" width="1192" medium="image"/>
                </item>"#
            )
        };
        let feed = [
            item("Death &amp; the Mountain", "nonadult", "https://x/1.jpg?t=1&amp;u=2"),
            item("Death Mountain", "adult", "https://x/2.jpg"),
            item("Death Mountain", "nonadult", "https://x/w_1,h_2,blur_51/3.jpg"),
            item("Death Mountain, AI art", "nonadult", "https://x/4.jpg"),
            item("Purah", "nonadult", "https://x/5.jpg"),
        ]
        .concat();
        let found = deviations(&feed, &query);
        assert_eq!(found.len(), 1, "{found:?}");
        let found = &found[0];
        assert_eq!(found.image, "https://x/1.jpg?t=1&u=2");
        assert_eq!(found.thumb, "https://x/300.jpg?a=1&b=2");
        assert_eq!(found.title, "Death & the Mountain");
        assert_eq!(found.artist, "Jane's-Art");
        assert_eq!((found.year, found.maybe_generated), (Some(2015), false));
        assert_eq!(
            found.size,
            Some(ImageSize {
                width: 1192,
                height: 670
            })
        );
        assert!(found.larger_on_page);

        let found = deviations(&feed, &Query { nsfw: true, ..query });
        let images: Vec<&str> = found.iter().map(|art| art.image.as_str()).collect();
        assert_eq!(images, ["https://x/1.jpg?t=1&u=2", "https://x/2.jpg"]);
        assert!(!found[0].maybe_adult && found[1].maybe_adult);
    }

    #[test]
    fn leaves_out_the_young_from_what_isnt_for_everyone() {
        let theme = zelda();
        let query = |nsfw| Query {
            wish: "Link",
            kind: None,
            theme: &theme,
            more: None,
            nsfw,
        };
        let left_out = |tags: &str, is_general, nsfw| is_left_out(&tags.split(' ').collect(), is_general, &query(nsfw));
        assert!(left_out("link comic", true, true));
        assert!(left_out("link swimsuit", true, false));
        assert!(!left_out("link swimsuit", false, true));
        assert!(!left_out("link child", true, false));
        assert!(!left_out("link child", true, true));
        assert!(left_out("link child", false, true));
        assert!(left_out("young_link", false, true));
        assert!(!left_out("young_link", true, true));
        assert!(left_out("link child swimsuit", true, true));
        assert!(left_out("link shota", true, false));
    }
}
