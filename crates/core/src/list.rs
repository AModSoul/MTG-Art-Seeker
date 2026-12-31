//! Reads a pasted or exported card list: one card per line, in the forms deck
//! sites export — `Damnation`, `4 Damnation`, `4x Damnation (TSR) 106 *F*`,
//! `Damnation [TSR] (106)`.

use std::{path::Path, sync::LazyLock};

use encoding_rs::{Encoding, WINDOWS_1252};
use regex::Regex;
use serde::Serialize;
use ts_rs::TS;

/// One card asked for by a line of the list.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct CardLine {
    /// The line as written, trimmed.
    pub line: String,
    pub name: String,
    /// The set code, lower case, when the line gives one.
    pub set: Option<String>,
    /// The collector number, when the line gives one after the set.
    pub number: Option<String>,
}

impl CardLine {
    pub fn named(name: impl Into<String>) -> Self {
        let name = name.into();
        Self {
            line: name.clone(),
            name,
            set: None,
            number: None,
        }
    }

    /// `Name (SET) 123`, with whichever of the set and number the line had.
    pub fn label(&self) -> String {
        match (&self.set, &self.number) {
            (Some(set), Some(number)) => format!("{} ({}) {number}", self.name, set.to_uppercase()),
            (Some(set), None) => format!("{} ({})", self.name, set.to_uppercase()),
            _ => self.name.clone(),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum SkipReason {
    /// A section heading such as `Sideboard` or `Creatures (12)`.
    Heading,
    /// A line starting `#` or `//`.
    Comment,
}

/// A line that isn't a card.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SkippedLine {
    pub line: String,
    pub reason: SkipReason,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ParsedList {
    pub cards: Vec<CardLine>,
    pub skipped: Vec<SkippedLine>,
}

/// A card list read from a file.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct ListFile {
    pub text: String,
    /// The file's name without its extension: what the list's folder is called.
    pub name: String,
}

impl ListFile {
    pub fn read(path: &Path) -> std::io::Result<Self> {
        Ok(Self {
            text: decode(std::fs::read(path)?, legacy_encoding())?,
            name: path
                .file_stem()
                .map(|stem| stem.to_string_lossy().into_owned())
                .unwrap_or_default(),
        })
    }
}

/// The encoding of the computer's older programs, which Excel still writes its
/// plain CSV in: on Windows, whichever its language has.
fn legacy_encoding() -> &'static Encoding {
    #[cfg(windows)]
    {
        let page = windows_registry::LOCAL_MACHINE
            .open(r"SYSTEM\CurrentControlSet\Control\Nls\CodePage")
            .and_then(|key| key.get_string("ACP"));
        if let Some(encoding) = page.ok().and_then(|page| code_page(&page)) {
            return encoding;
        }
    }
    WINDOWS_1252
}

/// The encoding Windows numbers `page`.
#[cfg_attr(not(windows), allow(dead_code))]
fn code_page(page: &str) -> Option<&'static Encoding> {
    let label = match page {
        "932" => "shift_jis",
        "936" => "gbk",
        "949" => "euc-kr",
        "950" => "big5",
        page => &format!("windows-{page}"),
    };
    Encoding::for_label(label.as_bytes())
}

/// A file's text: UTF-8, UTF-16, which is what Excel calls Unicode text, or
/// else `legacy`.
fn decode(bytes: Vec<u8>, legacy: &'static Encoding) -> std::io::Result<String> {
    if let Some((encoding, _)) = Encoding::for_bom(&bytes) {
        return Ok(encoding.decode(&bytes).0.into_owned());
    }
    String::from_utf8(bytes).or_else(|error| {
        let bytes = error.into_bytes();
        // A spreadsheet or an image, not text in another encoding.
        if bytes.contains(&0) {
            return Err(std::io::Error::new(
                std::io::ErrorKind::InvalidData,
                "it isn't a text file",
            ));
        }
        Ok(legacy.decode(&bytes).0.into_owned())
    })
}

/// Section headings deck sites put in their exports. A line that is one of
/// these, with or without a trailing `:` or `(count)`, is skipped.
const HEADINGS: &[&str] = &[
    "about",
    "artifacts",
    "attractions",
    "battles",
    "commander",
    "commanders",
    "companion",
    "companions",
    "considering",
    "creatures",
    "deck",
    "enchantments",
    "instants",
    "lands",
    "main",
    "main deck",
    "mainboard",
    "maybe",
    "maybeboard",
    "other",
    "planeswalkers",
    "side",
    "sideboard",
    "sorceries",
    "spells",
    "stickers",
    "tokens",
];

/// A leading count: `4 `, `4x `, `SB: 2 `. Capped at three digits so names
/// such as `1996 World Champion` keep their number.
static QUANTITY: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?i)^(?:SB:\s*)?(?<count>\d{1,3})x?\s+(?<card>.+)$").unwrap());

/// `Name (SET)` with an optional collector number — `123`, `(123)` or
/// `{123}`; anything after it — foil markers, Archidekt categories and tags —
/// is ignored. A set code has no spaces, so `B.F.M. (Big Furry Monster)` stays
/// a name.
static SET_NUMBER: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"^(.+?)\s+\(([A-Za-z0-9]{2,8})\)(?:\s+([^\s\[\^*]+))?(?:\s.*)?$").unwrap());

/// `Name [SET] 123`, with the number bare, in `(…)` or in `{…}` as this app
/// names its files. The number is required, so an Archidekt category such as
/// `[Removal]` isn't read as a set; it must hold a digit, and anything after
/// it is ignored.
static BRACKET_SET_NUMBER: LazyLock<Regex> = LazyLock::new(|| {
    Regex::new(r"^(.+?)\s+\[([A-Za-z0-9]{2,8})\]\s*([({]?[^\s\[\]^*(){}]*\d[^\s\[\]^*(){}]*[)}]?)(?:\s.*)?$").unwrap()
});

/// Trailing markers on a line without a set: `*F*`, `*E*`, `^tag^`, `[Category]`.
static MARKERS: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r"(?:\s+(?:\*[A-Za-z]+\*|\^[^^]*\^|\[[^\]]*\]))+$").unwrap());

static HEADING_COUNT: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s*\(\d+\)$").unwrap());

pub fn parse_list(text: &str) -> ParsedList {
    let mut parsed = ParsedList::default();
    // Files saved by Notepad and PowerShell start with a byte order mark.
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    for raw in text.lines() {
        let line = raw.trim();
        if line.is_empty() {
            continue;
        }
        let skip = |reason| SkippedLine {
            line: line.to_owned(),
            reason,
        };
        if line.starts_with('#') || line.starts_with("//") {
            parsed.skipped.push(skip(SkipReason::Comment));
        } else if is_heading(line) {
            parsed.skipped.push(skip(SkipReason::Heading));
        } else if let Some(card) = parse_line(line) {
            parsed.cards.push(card);
        }
    }
    parsed
}

pub fn parse_line(line: &str) -> Option<CardLine> {
    let line = line.trim();
    let mut rest = line
        .strip_prefix("SB:")
        .or_else(|| line.strip_prefix("sb:"))
        .unwrap_or(line)
        .trim();
    if let Some(captures) = QUANTITY.captures(rest) {
        rest = captures.name("card").map_or(rest, |m| m.as_str());
    }
    let captures = BRACKET_SET_NUMBER.captures(rest).or_else(|| SET_NUMBER.captures(rest));
    let (name, set, number) = match captures {
        Some(captures) => (
            captures[1].trim().to_owned(),
            Some(captures[2].to_lowercase()),
            captures.get(3).map(|m| unwrap_number(m.as_str())),
        ),
        None => (MARKERS.replace(rest, "").trim().to_owned(), None, None),
    };
    (!name.is_empty()).then(|| CardLine {
        line: line.to_owned(),
        name,
        set,
        number,
    })
}

/// How many of the card a line asks for, when it says: `4` in `4x Damnation`.
pub fn line_count(line: &str) -> Option<u32> {
    QUANTITY.captures(line.trim())?["count"].parse().ok()
}

/// `106` from `(106)` or `{106}`.
fn unwrap_number(number: &str) -> String {
    number
        .trim_start_matches(['(', '{'])
        .trim_end_matches([')', '}'])
        .to_owned()
}

fn is_heading(line: &str) -> bool {
    let bare = line.trim_end_matches(':').trim();
    let bare = HEADING_COUNT.replace(bare, "");
    let bare = bare.trim_end_matches(':').trim().to_lowercase();
    HEADINGS.contains(&bare.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card(name: &str, set: Option<&str>, number: Option<&str>) -> (String, Option<String>, Option<String>) {
        (name.to_owned(), set.map(str::to_owned), number.map(str::to_owned))
    }

    fn parse(line: &str) -> (String, Option<String>, Option<String>) {
        let c = parse_line(line).expect("parses");
        (c.name, c.set, c.number)
    }

    #[test]
    fn reads_names() {
        assert_eq!(parse("Damnation"), card("Damnation", None, None));
        assert_eq!(parse("  Fire // Ice  "), card("Fire // Ice", None, None));
        assert_eq!(
            parse("B.F.M. (Big Furry Monster)"),
            card("B.F.M. (Big Furry Monster)", None, None)
        );
        assert_eq!(parse("1996 World Champion"), card("1996 World Champion", None, None));
    }

    #[test]
    fn strips_counts() {
        assert_eq!(parse("4 Damnation"), card("Damnation", None, None));
        assert_eq!(parse("4x Damnation"), card("Damnation", None, None));
        assert_eq!(parse("SB: 2 Damnation"), card("Damnation", None, None));
        assert_eq!(parse("100 Swamp"), card("Swamp", None, None));
    }

    #[test]
    fn reads_the_encodings_excel_writes() {
        let name = "Lim-Dûl's Vault";
        let utf_16 = |mark: [u8; 2], bytes: fn(u16) -> [u8; 2]| {
            let mut text = mark.to_vec();
            text.extend(name.encode_utf16().flat_map(bytes));
            text
        };
        for bytes in [
            name.as_bytes().to_vec(),
            format!("\u{feff}{name}").into_bytes(),
            b"Lim-D\xfbl's Vault".to_vec(),
            utf_16([0xff, 0xfe], u16::to_le_bytes),
            utf_16([0xfe, 0xff], u16::to_be_bytes),
        ] {
            assert_eq!(decode(bytes, WINDOWS_1252).unwrap(), name);
        }
        let cyrillic = code_page("1251").unwrap();
        assert_eq!(decode(b"\xcc\xe5\xf7".to_vec(), cyrillic).unwrap(), "Меч");
        assert_eq!(code_page("932"), Some(encoding_rs::SHIFT_JIS));
        // UTF-8, which isn't one of them.
        assert_eq!(code_page("65001"), None);
        assert!(decode(b"PK\x03\x04\x00\xff".to_vec(), WINDOWS_1252).is_err());
    }

    #[test]
    fn reads_counts() {
        assert_eq!(line_count("4x Damnation"), Some(4));
        assert_eq!(line_count(" SB: 2 Damnation"), Some(2));
        assert_eq!(line_count("Damnation"), None);
        assert_eq!(line_count("1996 World Champion"), None);
    }

    #[test]
    fn reads_sets_and_numbers() {
        assert_eq!(
            parse("Damnation (TSR) 106"),
            card("Damnation", Some("tsr"), Some("106"))
        );
        assert_eq!(parse("1 Damnation (tsr)"), card("Damnation", Some("tsr"), None));
        assert_eq!(
            parse("Bala Ged Recovery // Bala Ged Sanctuary (znr) 180"),
            card("Bala Ged Recovery // Bala Ged Sanctuary", Some("znr"), Some("180"))
        );
        assert_eq!(
            parse("Sol Ring (PLST) C21-263"),
            card("Sol Ring", Some("plst"), Some("C21-263"))
        );
        assert_eq!(parse("Plains (UNF) 235★"), card("Plains", Some("unf"), Some("235★")));
    }

    #[test]
    fn reads_bracketed_sets_and_numbers() {
        assert_eq!(
            parse("Damnation [TSR] (106)"),
            card("Damnation", Some("tsr"), Some("106"))
        );
        assert_eq!(
            parse("4x Sol Ring [PLST] (C21-263) *F*"),
            card("Sol Ring", Some("plst"), Some("C21-263"))
        );
        assert_eq!(
            parse("Bala Ged Recovery // Bala Ged Sanctuary [znr] (180)"),
            card("Bala Ged Recovery // Bala Ged Sanctuary", Some("znr"), Some("180"))
        );
        assert_eq!(parse("Plains [UNF] (235★)"), card("Plains", Some("unf"), Some("235★")));
        // A bare number, a number in braces as this app's file names have it,
        // and no space before it.
        let blightsteel = card("Blightsteel Colossus", Some("sld"), Some("1079"));
        assert_eq!(parse("1 Blightsteel Colossus [sld] 1079"), blightsteel);
        assert_eq!(parse("1 Blightsteel Colossus [sld] {1079}"), blightsteel);
        assert_eq!(parse("1 Blightsteel Colossus [sld](1079)"), blightsteel);
        assert_eq!(parse("1 Blightsteel Colossus [sld] 1079 *F*"), blightsteel);
        // Without a number, brackets are a category.
        assert_eq!(parse("1x Damnation [Removal]"), card("Damnation", None, None));
        assert_eq!(
            parse("1x Damnation [Removal] [Board Wipe]"),
            card("Damnation", None, None)
        );
    }

    #[test]
    fn unwraps_numbers_after_a_set_in_parentheses() {
        assert_eq!(
            parse("Damnation (TSR) {106}"),
            card("Damnation", Some("tsr"), Some("106"))
        );
        assert_eq!(
            parse("Damnation (TSR) (106)"),
            card("Damnation", Some("tsr"), Some("106"))
        );
    }

    #[test]
    fn ignores_markers() {
        assert_eq!(
            parse("1 Damnation (TSR) 106 *F*"),
            card("Damnation", Some("tsr"), Some("106"))
        );
        assert_eq!(parse("1 Damnation (TSR) *F*"), card("Damnation", Some("tsr"), None));
        assert_eq!(
            parse("1x Damnation (tsr) 106 [Removal] ^Have,#37d67a^"),
            card("Damnation", Some("tsr"), Some("106"))
        );
        assert_eq!(parse("1 Damnation *E*"), card("Damnation", None, None));
        assert_eq!(parse("1x Damnation [Removal]"), card("Damnation", None, None));
    }

    #[test]
    fn skips_headings_comments_and_blank_lines() {
        let parsed = parse_list("Commander\nAtraxa, Grand Unifier\n\n// tokens below\nSideboard (15):\nCreatures (2)\n2 Birds of Paradise\n");
        let names: Vec<_> = parsed.cards.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["Atraxa, Grand Unifier", "Birds of Paradise"]);
        let skipped: Vec<_> = parsed.skipped.iter().map(|s| (s.line.as_str(), s.reason)).collect();
        assert_eq!(
            skipped,
            [
                ("Commander", SkipReason::Heading),
                ("// tokens below", SkipReason::Comment),
                ("Sideboard (15):", SkipReason::Heading),
                ("Creatures (2)", SkipReason::Heading),
            ]
        );
    }

    #[test]
    fn ignores_a_byte_order_mark() {
        let parsed = parse_list("\u{feff}1 Blightsteel Colossus [sld] (1079)\n");
        assert_eq!(
            parsed.cards[0],
            CardLine {
                line: "1 Blightsteel Colossus [sld] (1079)".to_owned(),
                name: "Blightsteel Colossus".to_owned(),
                set: Some("sld".to_owned()),
                number: Some("1079".to_owned()),
            }
        );
    }

    #[test]
    fn labels() {
        assert_eq!(
            parse_line("4 Damnation (tsr) 106 *F*").unwrap().label(),
            "Damnation (TSR) 106"
        );
        assert_eq!(parse_line("4 Damnation").unwrap().label(), "Damnation");
    }
}
