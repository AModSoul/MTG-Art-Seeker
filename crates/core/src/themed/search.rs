//! Where to look for art of something, rather than for a card's own art.
//!
//! These are the addresses the finder window opens, for the user to look
//! through. The app makes no request to them itself: what it searches for the
//! user is in [`super::find`].

use reqwest::Url;
use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::{wishlist::Theme, young};
use crate::text::fold;

/// Where the user can look for art of a wish.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum ThemedSite {
    GoogleImages,
    /// Google Images, of pages from before generated art was common.
    GoogleImagesBefore,
    Artstation,
    Deviantart,
    Pixiv,
    /// Danbooru's all-ages site, or the whole of it.
    Danbooru,
    Wallhaven,
}

impl ThemedSite {
    pub const ALL: [Self; 7] = [
        Self::GoogleImages,
        Self::GoogleImagesBefore,
        Self::Artstation,
        Self::Deviantart,
        Self::Pixiv,
        Self::Danbooru,
        Self::Wallhaven,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::GoogleImages => "Google Images",
            Self::GoogleImagesBefore => "Google Images, before July 2022",
            Self::Artstation => "ArtStation",
            Self::Deviantart => "DeviantArt",
            Self::Pixiv => "Pixiv",
            Self::Danbooru => "Danbooru",
            Self::Wallhaven => "Wallhaven",
        }
    }
}

/// Midjourney and Stable Diffusion opened to everyone that summer: almost
/// nothing older is generated.
const BEFORE_GENERATED: &str = "2022-07-01";

/// Whether Wallhaven may be asked for `words` with what isn't safe for work, if `nsfw`
/// allows it, and what to add to them: it doesn't say what's in the pictures it finds,
/// so the search itself has to leave out what's never to be shown.
pub(super) fn on_wallhaven(words: &str, nsfw: bool) -> (bool, &'static str) {
    if nsfw && !young::is_mentioned(words) {
        (true, " -loli -shota -child -children -young -kid -teen -baby")
    } else if fold(words).split(' ').any(|word| word == "shota") {
        // Someone's name, which it couldn't find without.
        (false, " -loli")
    } else {
        (false, " -loli -shota")
    }
}

/// Where to open `site` to look for `wish`, something from `theme`. `None`
/// when there's nothing to look for. Unless `nsfw`, for what's safe for work, on
/// the sites whose address can say so: ArtStation and DeviantArt go by the user's
/// own settings there.
pub fn search_url(site: ThemedSite, wish: &str, theme: &Theme, nsfw: bool) -> Option<Url> {
    let wish = wish.trim();
    if wish.is_empty() {
        return None;
    }
    let words = with_theme(wish, theme.search_words());
    let without: String = theme.left_out().map(|word| format!(" -{}", quoted(word))).collect();
    let with = |url: &str, query: &[(&str, &str)]| {
        let mut url = Url::parse(url).expect("a valid URL");
        url.query_pairs_mut().extend_pairs(query);
        url
    };
    const GOOGLE: &str = "https://www.google.com/search";
    let safe = if nsfw { "off" } else { "active" };
    Some(match site {
        ThemedSite::GoogleImages => with(
            GOOGLE,
            &[("udm", "2"), ("safe", safe), ("q", &format!("{words} art{without}"))],
        ),
        ThemedSite::GoogleImagesBefore => with(
            GOOGLE,
            &[
                ("udm", "2"),
                ("safe", safe),
                ("q", &format!("{words} art before:{BEFORE_GENERATED}{without}")),
            ],
        ),
        ThemedSite::Artstation => with(
            "https://www.artstation.com/search",
            &[("sort_by", "relevance"), ("query", &words)],
        ),
        ThemedSite::Deviantart => with("https://www.deviantart.com/search", &[("q", &words)]),
        ThemedSite::Pixiv => {
            let mut url = Url::parse("https://www.pixiv.net/tags").expect("a valid URL");
            url.path_segments_mut()
                .expect("an http URL")
                .extend([words.as_str(), "artworks"]);
            if !nsfw {
                url.query_pairs_mut().append_pair("mode", "safe");
            }
            url
        }
        // Two tags are all a visitor can search for. The theme is worth more
        // than leaving out generated art, which is rare there: `*link*` alone
        // finds everyone blinking. The stars find `goron_mask_(zelda)`, and
        // `the_legend_of_zelda` for `zelda`.
        ThemedSite::Danbooru => {
            let second = match tag(theme.search_words()) {
                theme if theme.is_empty() => "-ai-generated".to_owned(),
                theme => format!("*{theme}*"),
            };
            with(
                if nsfw {
                    "https://danbooru.donmai.us/posts"
                } else {
                    "https://safebooru.donmai.us/posts"
                },
                &[("tags", &format!("*{}* {second}", tag(wish)))],
            )
        }
        ThemedSite::Wallhaven => {
            let (nsfw, never) = on_wallhaven(&words, nsfw);
            with(
                "https://wallhaven.cc/search",
                &[
                    ("q", &format!("{words}{without}{never}")),
                    // General and anime, not photos of people.
                    ("categories", "110"),
                    // Safe for work, nearly so, and not: it shows the last only to those
                    // signed in.
                    ("purity", if nsfw { "111" } else { "100" }),
                    ("sorting", "relevance"),
                ],
            )
        }
    })
}

/// Whether `page` is a list of what was found, or of everything under a tag:
/// nowhere to find a picture again, or who made it.
pub fn is_search(page: &str) -> bool {
    let Ok(url) = Url::parse(page) else { return false };
    let host = url.host_str().unwrap_or_default().trim_start_matches("www.");
    let path: Vec<&str> = url
        .path_segments()
        .into_iter()
        .flatten()
        .filter(|part| !part.is_empty())
        .collect();
    match (host, path.as_slice()) {
        ("artstation.com", ["search" | "channels", ..]) => true,
        ("deviantart.com", ["search" | "tag", ..]) => true,
        ("wallhaven.cc", ["search" | "tag" | "toplist" | "latest" | "hot" | "random", ..]) => true,
        // In any country: `google.co.uk`.
        (host, ["search" | "imgres", ..]) => host == "lens.google.com" || host.starts_with("google."),
        // With or without a language: `/en/tags/…`.
        ("pixiv.net", ["tags", ..] | [_, "tags", ..]) => true,
        // One post is `/posts/123`.
        ("safebooru.donmai.us" | "danbooru.donmai.us", ["posts"]) => true,
        _ => false,
    }
}

/// `word` as search engines take it: in quotes, if it's more than one.
pub(super) fn quoted(word: &str) -> String {
    let word = word.replace('"', "");
    if word.contains(char::is_whitespace) {
        format!("\"{word}\"")
    } else {
        word
    }
}

/// `wish` and the theme's words, unless it has them already.
pub(super) fn with_theme(wish: &str, theme: &str) -> String {
    if theme.is_empty() || wish.to_lowercase().contains(&theme.to_lowercase()) {
        wish.to_owned()
    } else {
        format!("{wish} {theme}")
    }
}

/// `wish` as a Danbooru tag: `nayru's_love`. A star would match anything, and
/// a space would start another tag. Its tags are plain ASCII: `pokemon`.
pub(super) fn tag(wish: &str) -> String {
    deunicode::deunicode(wish)
        .replace('*', "")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join("_")
        .to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn zelda() -> Theme {
        Theme {
            name: "The Legend of Zelda".into(),
            search: "zelda".into(),
            ..Theme::default()
        }
    }

    fn url(site: ThemedSite, wish: &str) -> String {
        search_url(site, wish, &zelda(), false).unwrap().into()
    }

    #[test]
    fn looks_for_the_wish_and_its_theme() {
        let castle = |site| url(site, "Hyrule Castle");
        assert_eq!(
            castle(ThemedSite::GoogleImages),
            "https://www.google.com/search?udm=2&safe=active&q=Hyrule+Castle+zelda+art"
        );
        assert_eq!(
            castle(ThemedSite::GoogleImagesBefore),
            "https://www.google.com/search?udm=2&safe=active&q=Hyrule+Castle+zelda+art+before%3A2022-07-01"
        );
        assert_eq!(
            castle(ThemedSite::Artstation),
            "https://www.artstation.com/search?sort_by=relevance&query=Hyrule+Castle+zelda"
        );
        assert_eq!(
            castle(ThemedSite::Deviantart),
            "https://www.deviantart.com/search?q=Hyrule+Castle+zelda"
        );
        assert_eq!(
            castle(ThemedSite::Pixiv),
            "https://www.pixiv.net/tags/Hyrule%20Castle%20zelda/artworks?mode=safe"
        );
        assert_eq!(
            castle(ThemedSite::Danbooru),
            "https://safebooru.donmai.us/posts?tags=*hyrule_castle*+*zelda*"
        );
        assert_eq!(
            castle(ThemedSite::Wallhaven),
            "https://wallhaven.cc/search?q=Hyrule+Castle+zelda+-loli+-shota&categories=110&purity=100&sorting=relevance"
        );
    }

    #[test]
    fn looks_past_what_is_safe_only_when_allowed() {
        let castle = |site| String::from(search_url(site, "Hyrule Castle", &zelda(), true).unwrap());
        assert_eq!(
            castle(ThemedSite::GoogleImages),
            "https://www.google.com/search?udm=2&safe=off&q=Hyrule+Castle+zelda+art"
        );
        assert_eq!(
            castle(ThemedSite::Pixiv),
            "https://www.pixiv.net/tags/Hyrule%20Castle%20zelda/artworks"
        );
        assert_eq!(
            castle(ThemedSite::Danbooru),
            "https://danbooru.donmai.us/posts?tags=*hyrule_castle*+*zelda*"
        );
        assert!(castle(ThemedSite::Wallhaven).contains("&purity=111&"));
        for site in ThemedSite::ALL {
            assert!(is_search(&castle(site)), "{}", site.name());
        }
    }

    #[test]
    fn keeps_the_young_out_of_what_wallhaven_finds() {
        let asked = |words, nsfw| {
            let (nsfw, never) = on_wallhaven(words, nsfw);
            (nsfw, never.contains("-shota"), never.contains("-child"))
        };
        assert_eq!(asked("Hyrule Castle", false), (false, true, false));
        assert_eq!(asked("Hyrule Castle", true), (true, true, true));
        // Not without what it's asked for, and so only what's safe for work.
        assert_eq!(asked("Young Link", true), (false, true, false));
        assert_eq!(asked("Shota Aizawa", true), (false, false, false));
    }

    #[test]
    fn keeps_a_wish_from_changing_the_search() {
        assert_eq!(
            url(ThemedSite::Danbooru, "* rating:explicit &x=1"),
            "https://safebooru.donmai.us/posts?tags=*rating%3Aexplicit_%26x%3D1*+*zelda*"
        );
        assert_eq!(
            url(ThemedSite::Pixiv, "a/../b"),
            "https://www.pixiv.net/tags/a%2F..%2Fb%20zelda/artworks?mode=safe"
        );
    }

    #[test]
    fn adds_the_theme_only_where_its_missing() {
        assert_eq!(with_theme("Princess Zelda", "zelda"), "Princess Zelda");
        assert_eq!(with_theme("Link", ""), "Link");
        let unnamed = Theme {
            name: "Okami".into(),
            search: " ".into(),
            ..Theme::default()
        };
        assert_eq!(with_theme("Issun", unnamed.search_words()), "Issun Okami");
    }

    #[test]
    fn leaves_out_generated_art_on_danbooru_without_a_theme() {
        let url = search_url(ThemedSite::Danbooru, "Link", &Theme::default(), false).unwrap();
        assert_eq!(url.query(), Some("tags=*link*+-ai-generated"));
    }

    #[test]
    fn tells_a_search_from_a_pictures_page() {
        for site in ThemedSite::ALL {
            assert!(is_search(&url(site, "Hyrule Castle")), "{}", site.name());
        }
        for page in [
            "https://www.google.co.uk/search?udm=2&q=art#vhid=1",
            "https://lens.google.com/search?p=abc",
            "https://www.pixiv.net/en/tags/zelda/artworks",
            "https://www.deviantart.com/tag/zelda",
            "https://wallhaven.cc/tag/1777",
            "https://wallhaven.cc/toplist?page=2",
        ] {
            assert!(is_search(page), "{page}");
        }
        for page in [
            "https://www.artstation.com/artwork/abc",
            "https://www.deviantart.com/jane/art/Triforce-1",
            "https://www.pixiv.net/en/artworks/1",
            "https://safebooru.donmai.us/posts/123?q=zelda",
            "https://wallhaven.cc/w/abc",
            "https://example.com/search",
            "nonsense",
        ] {
            assert!(!is_search(page), "{page}");
        }
    }

    #[test]
    fn leaves_words_out_where_a_site_can() {
        let theme = Theme {
            leave_out: "chibi, fan game,, ".into(),
            ..zelda()
        };
        let query = |site| {
            let url = search_url(site, "Link", &theme, false).unwrap();
            let (_, words) = url.query_pairs().find(|(name, _)| name == "q").unwrap();
            words.into_owned()
        };
        assert_eq!(query(ThemedSite::GoogleImages), r#"Link zelda art -chibi -"fan game""#);
        assert_eq!(
            query(ThemedSite::Wallhaven),
            r#"Link zelda -chibi -"fan game" -loli -shota"#
        );
    }

    #[test]
    fn looks_for_nothing_without_a_wish() {
        for site in ThemedSite::ALL {
            assert_eq!(search_url(site, " ", &zelda(), false), None);
        }
    }
}
