//! What keeps the young out of pictures that aren't for everyone, whatever the user
//! allows. It goes by what's said of a picture: nothing here looks at one.

use std::sync::LazyLock;

use regex::Regex;

use crate::text::fold;

fn pattern(pattern: &str) -> Regex {
    Regex::new(pattern).expect("a valid pattern")
}

/// `text` in ASCII, with a space for whatever isn't a letter or a digit. An emoji would
/// be written out, and run into the word beside it.
fn words(text: &str) -> String {
    fold(&text.replace(|c: char| !c.is_alphanumeric(), " "))
}

/// Whether `text` says that a picture sexualises the young. Such a picture is never
/// shown, however it's rated.
pub(super) fn is_sexualised(text: &str) -> bool {
    // Not Lolita, which is a fashion.
    static WORDS: LazyLock<Regex> =
        LazyLock::new(|| pattern(r"\b(loli(s|art|hentai|porn)?|(loli|shota|toddler) ?cons?)\b"));
    // Japanese has no spaces.
    static JAPANESE: LazyLock<Regex> = LazyLock::new(|| pattern("ロリコン|ショタコン"));
    WORDS.is_match(&words(text)) || JAPANESE.is_match(text)
}

/// Whether `text` speaks of the young at all, and so whether a picture it's said of
/// is only shown if it's rated for everyone. It would rather take too much to than
/// too little: `Kid Icarus`, and Shota, which is also a name.
pub(super) fn is_mentioned(text: &str) -> bool {
    // A hashtag runs its words together: `#ZeldaYoungLink`. Not to take in kidnapping,
    // Lolita or a lollipop spelt wrong.
    static WORDS: LazyLock<Regex> = LazyLock::new(|| {
        pattern(
            r"(?x)
                young | child | toddler | kindergart | school\ ?(girl|boy)
                | \b(
                    (pre\ ?)?teen\w* | shota\w* | kid([\w--[n]]\w*)? | baby\w* | babies
                    | loli([\w--[tp]]\w*)? | minors? | under\ ?aged? | aged\ down
                    | little\ ?(girl|boy|sister|brother)s? | ([1-9]|1[0-7])\ ?(yo|y\ o|years?\ old)
                )\b",
        )
    });
    // The first two are also in other words written in katakana, such as Gloria and
    // Lolita.
    static JAPANESE: LazyLock<Regex> = LazyLock::new(|| {
        pattern("(^|[^ァ-ヶー])(ロリ([^ー]|$)|ショタ)|幼|子供|子ども|こども|児童|女児|男児|少女|少年|小学生|中学生")
    });
    is_sexualised(text) || WORDS.is_match(&words(text)) || JAPANESE.is_match(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tells_what_sexualises_the_young() {
        for text in [
            "loli",
            "Zelda #loliart",
            "two lolis",
            "lolicon",
            "loli-con",
            "\u{2764}\u{fe0f}loli",
            "Shotacon",
            "ロリコン",
        ] {
            assert!(is_sexualised(text), "{text}");
        }
        for text in [
            "Shota Aizawa",
            "Aizawa Shota concept art",
            "gothic lolita fashion",
            "lolipop",
            "Young Link",
            "グロリア",
        ] {
            assert!(!is_sexualised(text), "{text}");
        }
    }

    #[test]
    fn tells_what_speaks_of_the_young() {
        for text in [
            "Young Link",
            "#YoungLink #Zelda",
            "#ZeldaYoungLink",
            "#KidLink",
            "#BabyZelda",
            "#lolifanart",
            "\u{2728}Young Link\u{2728}",
            "\u{2764}kids\u{2764}",
            "a child",
            "children playing",
            "kids",
            "babies",
            "teenage witch",
            "pre-teen",
            "school girl",
            "Link, 12yo",
            "9 years old",
            "shota",
            "loli",
            "こどもリンク",
            "幼いゼルダ",
            "ショタリンク",
            "ロリキャラ",
            "#ロリ",
        ] {
            assert!(is_mentioned(text), "{text}");
        }
        for text in [
            "Princess Zelda",
            "Link, 25 years old",
            "118 yo",
            "Kidnapped by Ganon",
            "seventeen canteens",
            "Lolita dress",
            "グロリア",
            "フロリダ",
            "ゼルダ",
        ] {
            assert!(!is_mentioned(text), "{text}");
        }
    }
}
