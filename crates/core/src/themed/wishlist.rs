//! Reads a wish list: a deck's cards, and what each one's art should show.
//!
//! It comes as a spreadsheet (CSV, or TSV, which is what copying cells
//! pastes), as JSON, or as a plain card list with nothing wished for yet:
//! [`read`] tells which. `docs/themed-decks.md` describes the columns and the
//! JSON for the people and programs that write them.

use std::sync::LazyLock;

use regex::Regex;
use serde::{de::DeserializeOwned, Deserialize, Deserializer, Serialize};
use ts_rs::TS;

use super::save::ArtShape;
use crate::{
    list::{line_count, parse_list},
    Error, Result,
};

/// The version of the JSON this app reads.
const SCHEMA_VERSION: u32 = 1;

/// A deck's cards, and what each one's art should show.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct WishList {
    pub title: String,
    pub theme: Theme,
    pub cards: Vec<WishCard>,
}

/// What the deck is themed on.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(default, rename_all = "camelCase")]
#[ts(export)]
pub struct Theme {
    /// `The Legend of Zelda`.
    pub name: String,
    /// The words added to each search, `zelda`; the name when blank.
    pub search: String,
    /// What no picture may be called or tagged, separated by commas:
    /// `chibi, cosplay`.
    pub leave_out: String,
    /// The addresses of wikis about it, separated by commas, for its official
    /// art: `zelda.fandom.com`.
    pub wikis: String,
    /// The only shape of picture to look for; any, without one. A card can have its
    /// own: [`WishCard::shape`].
    #[serde(deserialize_with = "if_known")]
    pub shape: Option<ArtShape>,
}

impl Theme {
    /// The words to add to a search, which may be none.
    pub fn search_words(&self) -> &str {
        match self.search.trim() {
            "" => self.name.trim(),
            words => words,
        }
    }

    /// The words of [`Self::leave_out`].
    pub fn left_out(&self) -> impl Iterator<Item = &str> {
        parts(&self.leave_out)
    }

    /// The addresses in [`Self::wikis`].
    pub fn wiki_addresses(&self) -> impl Iterator<Item = &str> {
        parts(&self.wikis)
    }
}

fn parts(text: &str) -> impl Iterator<Item = &str> {
    text.split([',', '\n']).map(str::trim).filter(|part| !part.is_empty())
}

/// One of the deck's cards.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WishCard {
    /// The Magic card's name.
    pub name: String,
    /// The set code, lower case, when the list gives one.
    #[serde(default)]
    pub set: Option<String>,
    #[serde(default, deserialize_with = "text_or_number")]
    pub collector_number: Option<String>,
    #[serde(default = "one")]
    pub quantity: u32,
    /// The name it's reskinned with.
    #[serde(default)]
    pub nickname: String,
    /// Where in the theme that is from: a game or an episode.
    #[serde(default)]
    pub from: String,
    #[serde(default)]
    pub idea: Idea,
    /// What its art could show, best first.
    #[serde(default)]
    pub wishes: Vec<Wish>,
    /// What the art should look like, for the person looking.
    #[serde(default)]
    pub notes: String,
    /// Where the list says its art is, if it was found before.
    #[serde(default)]
    pub link: String,
    /// Who the list says made that art.
    #[serde(default)]
    pub artist: String,
    #[serde(default, deserialize_with = "if_known")]
    pub shape: RowShape,
}

/// What this app doesn't know loses only itself, not the list it's in.
fn if_known<'de, D: Deserializer<'de>, T: Default + DeserializeOwned>(
    deserializer: D,
) -> std::result::Result<T, D::Error> {
    let value = serde_json::Value::deserialize(deserializer)?;
    Ok(serde_json::from_value(value).unwrap_or_default())
}

/// The shape of picture to look for, for one card.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum RowShape {
    /// [`Theme::shape`].
    #[default]
    Deck,
    /// Any, whatever the deck's is.
    Any,
    Wide,
    Square,
    Tall,
}

impl RowShape {
    /// The only shape to look for in a deck that looks for `decks`; any, if `None`.
    pub fn in_deck(self, decks: Option<ArtShape>) -> Option<ArtShape> {
        match self {
            Self::Deck => decks,
            Self::Any => None,
            Self::Wide => Some(ArtShape::Wide),
            Self::Square => Some(ArtShape::Square),
            Self::Tall => Some(ArtShape::Tall),
        }
    }
}

/// How settled it is what a card should show.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum Idea {
    Decided,
    #[default]
    Undecided,
    /// It keeps Magic's own art.
    KeepOriginal,
}

/// Something a card's art could show.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase", from = "WishIn")]
#[ts(export)]
pub struct Wish {
    pub name: String,
    pub kind: Option<WishKind>,
    /// Other names for the same thing.
    pub aliases: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum WishKind {
    Character,
    Creature,
    Item,
    Location,
    Event,
}

impl WishKind {
    fn read(text: &str) -> Option<Self> {
        Some(match text.trim().to_lowercase().as_str() {
            "character" | "person" => Self::Character,
            "creature" | "monster" | "enemy" => Self::Creature,
            "item" | "object" | "weapon" => Self::Item,
            "location" | "place" => Self::Location,
            "event" | "scene" => Self::Event,
            _ => return None,
        })
    }
}

/// A wish as the JSON gives it: just its name, or all of it.
#[derive(Deserialize)]
#[serde(untagged)]
enum WishIn {
    Name(String),
    Full {
        name: String,
        // Text, so that a kind this app doesn't know loses only itself.
        #[serde(default)]
        kind: Option<String>,
        #[serde(default)]
        aliases: Vec<String>,
    },
}

impl From<WishIn> for Wish {
    fn from(wish: WishIn) -> Self {
        match wish {
            WishIn::Name(name) => Self::named(name),
            WishIn::Full { name, kind, aliases } => Self {
                name,
                kind: kind.as_deref().and_then(WishKind::read),
                aliases,
            },
        }
    }
}

impl Wish {
    pub fn named(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            ..Self::default()
        }
    }
}

fn one() -> u32 {
    1
}

/// A collector number is text (`12a`), but JSON's writers often send `12`.
fn text_or_number<'de, D: Deserializer<'de>>(deserializer: D) -> std::result::Result<Option<String>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Value {
        Text(String),
        Number(u64),
    }
    Ok(Option::<Value>::deserialize(deserializer)?.map(|value| match value {
        Value::Text(text) => text,
        Value::Number(number) => number.to_string(),
    }))
}

/// Reads a wish list: JSON, a table with a header row, or else a card list.
pub fn read(text: &str) -> Result<WishList> {
    // Files saved by Notepad, PowerShell and Excel start with a byte order mark.
    let text = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut list = match text.trim_start().chars().next() {
        Some('{') => read_json(text)?,
        // A card list's line may start with a bracket; a list of cards in
        // JSON has a card straight after it.
        Some('[') if text.trim_start()[1..].trim_start().starts_with('{') => WishList {
            cards: serde_json::from_str(text)?,
            ..WishList::default()
        },
        _ => read_table(text).unwrap_or_else(|| read_card_list(text)),
    };
    for card in &mut list.cards {
        tidy(card);
    }
    list.cards.retain(|card| !card.name.is_empty());
    if list.cards.is_empty() {
        return Err(Error::Other("There are no cards in this list".into()));
    }
    Ok(list)
}

fn read_json(text: &str) -> Result<WishList> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Version {
        #[serde(default)]
        schema_version: Option<u32>,
    }
    let Version { schema_version } = serde_json::from_str(text)?;
    if schema_version.is_some_and(|version| version > SCHEMA_VERSION) {
        return Err(Error::Other(
            "This wish list was written for a newer version of the app".into(),
        ));
    }
    Ok(serde_json::from_str(text)?)
}

fn read_card_list(text: &str) -> WishList {
    let cards = parse_list(text)
        .cards
        .into_iter()
        // A spreadsheet's one column of cards, under its header.
        .filter(|card| !matches!(Column::of(&card.name), Some((Column::Name, _))))
        .map(|card| WishCard {
            quantity: line_count(&card.line).unwrap_or(1),
            set: card.set,
            collector_number: card.number,
            ..WishCard::named(card.name)
        })
        .collect();
    WishList {
        cards,
        ..WishList::default()
    }
}

impl WishCard {
    pub fn named(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            set: None,
            collector_number: None,
            quantity: 1,
            nickname: String::new(),
            from: String::new(),
            idea: Idea::default(),
            wishes: Vec::new(),
            notes: String::new(),
            link: String::new(),
            artist: String::new(),
            shape: RowShape::default(),
        }
    }
}

/// Trims a card's text, and fills in what follows from the rest of it: its
/// wishes, from its nickname.
fn tidy(card: &mut WishCard) {
    for text in [
        &mut card.name,
        &mut card.nickname,
        &mut card.from,
        &mut card.notes,
        &mut card.link,
        &mut card.artist,
    ] {
        *text = text.trim().to_owned();
    }
    let filled = |text: Option<String>| text.map(|text| text.trim().to_owned()).filter(|text| !text.is_empty());
    card.set = filled(card.set.take()).map(|set| set.to_lowercase());
    card.collector_number = filled(card.collector_number.take());
    card.quantity = card.quantity.max(1);
    for wish in &mut card.wishes {
        wish.name = wish.name.trim().to_owned();
        wish.aliases.retain(|alias| !alias.trim().is_empty());
    }
    card.wishes.retain(|wish| !wish.name.is_empty());
    if card.wishes.is_empty() {
        card.wishes = wishes_of(&card.nickname);
    }
}

/// What a nickname names: each side of a slash (`Morpha / Gyorg`), without
/// what only describes it (`Ganondorf, King of Evil`; `The Moon`). A name in
/// parentheses is another to look for: `Sage of Light (Rauru)`.
pub fn wishes_of(nickname: &str) -> Vec<Wish> {
    static SLASH: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s+//?\s+").unwrap());
    static PARENTHESES: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"\s*\(([^)]*)\)").unwrap());
    let outside = PARENTHESES.replace_all(nickname, "");
    let inside = PARENTHESES
        .captures_iter(nickname)
        .filter_map(|captures| captures.get(1))
        .map(|name| name.as_str())
        // `(falling)` only describes it.
        .filter(|name| name.starts_with(char::is_uppercase));
    let mut wishes: Vec<Wish> = Vec::new();
    for name in SLASH.split(&outside).chain(inside.flat_map(|names| SLASH.split(names))) {
        let name = name.split(", ").next().unwrap_or(name).trim();
        let name = match name.split_once(' ') {
            Some((the, rest)) if the.eq_ignore_ascii_case("the") => rest.trim(),
            _ => name,
        };
        if !name.is_empty() && !wishes.iter().any(|wish| wish.name.eq_ignore_ascii_case(name)) {
            wishes.push(Wish::named(name));
        }
    }
    wishes
}

// --- Tables -----------------------------------------------------------------

/// What a column holds.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Column {
    Name,
    Quantity,
    Set,
    Number,
    Nickname,
    Kind,
    From,
    Idea,
    Notes,
    Link,
    Artist,
}

impl Column {
    /// The column a header names, by the words in it, and whether it can't
    /// mean another: `Reskin Name` can't, and `Reskin` may only say whether the
    /// card has one. Another tracker's words for something else (`Alter
    /// Status`, `Deck Notes`, `Game Changer`) must not match.
    fn of(header: &str) -> Option<(Self, bool)> {
        let header = header.trim().trim_start_matches('#').trim().to_lowercase();
        let words: Vec<&str> = header.split(|c: char| !c.is_alphanumeric()).collect();
        let has = |wanted: &[&str]| {
            let is_wanted = |word: &str| wanted.contains(&word);
            words
                .iter()
                .any(|word| is_wanted(word) || word.strip_suffix('s').is_some_and(is_wanted))
        };
        let says = |phrases: &[&str]| phrases.iter().any(|phrase| header.contains(phrase));
        let is = |headers: &[&str]| headers.contains(&header.as_str());
        let reskin =
            says(&["nickname", "flavor name", "flavour name"]) || words.iter().any(|word| word.starts_with("reskin"));

        Some(if has(&["status"]) {
            let of_the_idea = reskin || has(&["flavor", "flavour", "idea"]);
            if !of_the_idea && !is(&["status"]) {
                return None;
            }
            (Self::Idea, of_the_idea)
        } else if is(&["idea"]) {
            (Self::Idea, true)
        } else if says(&["art source", "art link"]) || is(&["link"]) {
            (Self::Link, !is(&["link"]))
        } else if says(&["art concept", "art notes", "art idea"]) || reskin && has(&["note"]) && !says(&["name"]) {
            (Self::Notes, true)
        } else if says(&["artist"]) {
            (Self::Artist, true)
        } else if reskin {
            (Self::Nickname, says(&["name"]))
        } else if says(&["card name"]) || is(&["card", "name"]) {
            (Self::Name, says(&["card name"]))
        } else if says(&["qty", "quantity"]) || is(&["count"]) {
            (Self::Quantity, true)
        } else if is(&["set", "set code"]) {
            (Self::Set, true)
        } else if is(&["collector number", "number"]) {
            (Self::Number, true)
        } else if is(&["kind"]) {
            (Self::Kind, true)
        } else if has(&["game", "lore", "episode", "book"]) && !has(&["changer"]) {
            (Self::From, is(&["game", "lore", "episode", "book"]))
        } else {
            return None;
        })
    }
}

/// How far down a header row is looked for: below a title and a summary.
const HEADER_WITHIN: usize = 20;

/// The cards of a table, or `None` if it has no header row this app knows:
/// one that names the card's column, and another. A card list isn't one.
fn read_table(text: &str) -> Option<WishList> {
    // A spreadsheet's paste is split by tabs. Semicolons are what Excel
    // writes where a comma is the decimal point.
    let tables = b"\t,;".map(|delimiter| {
        csv::ReaderBuilder::new()
            .delimiter(delimiter)
            .has_headers(false)
            .flexible(true)
            .from_reader(text.as_bytes())
            .records()
            .filter_map(std::result::Result::ok)
            .collect::<Vec<csv::StringRecord>>()
    });
    // The other columns may all be ones this app doesn't know, but a row with
    // one it does is surer to be the header.
    [2, 1].into_iter().find_map(|known| {
        tables.iter().find_map(|rows| {
            let (at, columns) = rows
                .iter()
                .take(HEADER_WITHIN)
                .enumerate()
                .find_map(|(at, row)| Some((at, columns(row, known)?)))?;
            Some(WishList {
                cards: rows[at + 1..].iter().filter_map(|row| card_in(row, &columns)).collect(),
                ..WishList::default()
            })
        })
    })
}

/// What each column of a header row holds: of each kind, the first that can't
/// mean another, or else the first. `None` if it isn't one, which has more than
/// one header, and `known` of them that this app knows.
fn columns(row: &csv::StringRecord, known: usize) -> Option<Vec<(Column, usize)>> {
    let mut columns: Vec<(Column, usize)> = Vec::new();
    for sure in [true, false] {
        for (at, header) in row.iter().enumerate() {
            match Column::of(header) {
                Some((column, is_sure)) if is_sure == sure && !columns.iter().any(|(held, _)| *held == column) => {
                    columns.push((column, at));
                }
                _ => {}
            }
        }
    }
    let headers = row.iter().filter(|header| !header.trim().is_empty()).count();
    let names_cards = columns.iter().any(|(column, _)| *column == Column::Name);
    (names_cards && headers > 1 && columns.len() >= known).then_some(columns)
}

fn card_in(row: &csv::StringRecord, columns: &[(Column, usize)]) -> Option<WishCard> {
    let cell = |wanted: Column| {
        columns
            .iter()
            .find(|(column, _)| *column == wanted)
            .and_then(|(_, at)| row.get(*at))
            .unwrap_or_default()
            .trim()
    };
    let name = cell(Column::Name);
    if name.is_empty() {
        return None;
    }
    let text = |column| Some(cell(column).to_owned());
    let nickname = cell(Column::Nickname);
    let kind = WishKind::read(cell(Column::Kind));
    let wishes = wishes_of(nickname).into_iter().map(|wish| Wish { kind, ..wish });
    Some(WishCard {
        set: text(Column::Set),
        collector_number: text(Column::Number),
        quantity: count(cell(Column::Quantity)).unwrap_or(1),
        nickname: nickname.to_owned(),
        from: cell(Column::From).to_owned(),
        idea: if columns.iter().any(|(column, _)| *column == Column::Idea) {
            idea(cell(Column::Idea))
        } else if cell(Column::Nickname).is_empty() {
            Idea::Undecided
        } else {
            // A list that never says is only of what was settled on.
            Idea::Decided
        },
        wishes: wishes.collect(),
        notes: cell(Column::Notes).to_owned(),
        link: cell(Column::Link).to_owned(),
        artist: cell(Column::Artist).to_owned(),
        ..WishCard::named(name)
    })
}

/// `6`, `6x`, or a spreadsheet's `6.0`.
fn count(text: &str) -> Option<u32> {
    let digits: String = text.chars().take_while(char::is_ascii_digit).collect();
    digits.parse().ok()
}

fn idea(text: &str) -> Idea {
    let text = text.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|word| text.contains(word));
    if has(&["original", "keep"]) {
        Idea::KeepOriginal
    } else if has(&["undecided", "not "]) {
        Idea::Undecided
    } else if has(&["locked", "decided", "final", "done"]) {
        Idea::Decided
    } else {
        Idea::Undecided
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn takes_a_list_that_never_says_as_decided() {
        let list = read("Card Name\tNickname\nSol Ring\tTriforce\nForest\t\n").unwrap();
        let ideas: Vec<Idea> = list.cards.iter().map(|card| card.idea).collect();
        assert_eq!(ideas, [Idea::Decided, Idea::Undecided]);
        let list = read("Card Name\tNickname\tIdea\nSol Ring\tTriforce\t\n").unwrap();
        assert_eq!(list.cards[0].idea, Idea::Undecided);
    }

    #[test]
    fn a_cards_shape_comes_before_its_decks() {
        let list = read(
            r#"{ "theme": { "shape": "tall" }, "cards": [
                { "name": "Sol Ring" }, { "name": "Forest", "shape": "any" }, { "name": "Opt", "shape": "wide" }
            ] }"#,
        )
        .unwrap();
        let shapes: Vec<_> = list
            .cards
            .iter()
            .map(|card| card.shape.in_deck(list.theme.shape))
            .collect();
        assert_eq!(shapes, [Some(ArtShape::Tall), None, Some(ArtShape::Wide)]);

        let list = read(r#"{ "theme": { "shape": "any" }, "cards": [{ "name": "Opt", "shape": "round" }] }"#).unwrap();
        assert_eq!((list.theme.shape, list.cards[0].shape), (None, RowShape::Deck));
    }

    fn names(wishes: &[Wish]) -> Vec<&str> {
        wishes.iter().map(|wish| wish.name.as_str()).collect()
    }

    /// A tracker as people keep one: a title and a summary above the table,
    /// a tally beside it, and columns that are about something else.
    const TRACKER: &str = "\
My deck tracker\t\t\t\t\t\t\t\t\t\t\t\t
Locked: 2\t\t\t\t\t\t\t\t\t\t\t\t
\t\t\t\t\t\t\t\t\t\t\t\t
Qty\tCategory / Role\tMTG Card Name\tReskin Nickname\tGame / Lore Ref\tFlavor Status\tArt Concept / Notes\tArt Source / Link\tArtist Credit\tAlter Status\tDeck & Design Notes\t\tProgress
1.0\tRamp\tSol Ring\tThe Triforce\tOcarina of Time\tLocked\t\"Gold, on black\nand glowing\"\t\t\tNot Started\tFast\t\tTotal
6.0\tLand\tForest\tKokiri Forest / Lost Woods\t\tDraft Idea\t\thttps://example.com/art\tJane Doe\tNot Started\t\t\t100
1\tBoss\tErayo, Soratami Ascendant\t\t\tNeeds Idea\t\t\t\tNot Started\t\t\t
\t\t\t\t\t\t\t\t\t\t\t\tDone
";

    #[test]
    fn reads_a_tracker_pasted_from_a_spreadsheet() {
        let list = read(TRACKER).unwrap();
        assert_eq!(list.cards.len(), 3);

        let ring = &list.cards[0];
        assert_eq!((ring.name.as_str(), ring.quantity), ("Sol Ring", 1));
        assert_eq!(ring.nickname, "The Triforce");
        assert_eq!(names(&ring.wishes), ["Triforce"]);
        assert_eq!(ring.from, "Ocarina of Time");
        assert_eq!(ring.idea, Idea::Decided);
        assert_eq!(ring.notes, "Gold, on black\nand glowing");
        assert_eq!((ring.link.as_str(), ring.artist.as_str()), ("", ""));

        let forest = &list.cards[1];
        assert_eq!(forest.quantity, 6);
        assert_eq!(names(&forest.wishes), ["Kokiri Forest", "Lost Woods"]);
        assert_eq!(forest.idea, Idea::Undecided);
        assert_eq!(forest.link, "https://example.com/art");
        assert_eq!(forest.artist, "Jane Doe");

        assert!(list.cards[2].wishes.is_empty());
    }

    #[test]
    fn reads_csv_with_commas_or_semicolons() {
        let comma = "Name,Set,Collector Number,Nickname,Kind\n\"Erayo, Soratami Ascendant\",SOK,35,Midna,character\n";
        let card = &read(comma).unwrap().cards[0];
        assert_eq!(card.name, "Erayo, Soratami Ascendant");
        assert_eq!(card.set.as_deref(), Some("sok"));
        assert_eq!(card.collector_number.as_deref(), Some("35"));
        assert_eq!(card.wishes[0].kind, Some(WishKind::Character));

        let semicolon = "\u{feff}Card;Nickname\nSol Ring;Triforce\n";
        assert_eq!(read(semicolon).unwrap().cards[0].nickname, "Triforce");
    }

    #[test]
    fn needs_only_the_cards_column() {
        for text in [
            "My card name tracker\t\nCard Name\tSubject\nSol Ring\tTriforce\nForest\tLost Woods\n",
            "Name,Subject\nSol Ring,Triforce\nForest,Lost Woods\n",
            // One column copied alone: a card list, which has counts.
            "Card Name\nSol Ring\n1 Forest\n",
        ] {
            let list = read(text).unwrap();
            let names: Vec<_> = list.cards.iter().map(|card| card.name.as_str()).collect();
            assert_eq!(names, ["Sol Ring", "Forest"], "{text}");
        }
    }

    #[test]
    fn takes_the_header_that_says_it_best() {
        let card = |headers: &str, cells: &str| read(&format!("{headers}\n{cells}\n")).unwrap().cards.remove(0);
        let ring = card(
            "Card Name\tReskin Status\tReskinned?\tReskin Name\tGame Changer\tGame Plan\tGame\tReskin Notes",
            "Sol Ring\tLocked\tyes\tThe Triforce\tno\tramp\tOcarina of Time\tGold",
        );
        assert_eq!((ring.nickname.as_str(), ring.idea), ("The Triforce", Idea::Decided));
        assert_eq!((ring.from.as_str(), ring.notes.as_str()), ("Ocarina of Time", "Gold"));
        // With nothing better, what might be it is.
        for reskin in ["Reskin", "Reskinned as", "Reskin Concept", "Reskin Name / Notes"] {
            let ring = card(
                &format!("Card\t{reskin}\tEpisodes\tStatus"),
                "Sol Ring\tThe Triforce\tPilot\tLocked",
            );
            assert_eq!((ring.nickname.as_str(), ring.idea), ("The Triforce", Idea::Decided));
            assert_eq!(ring.from, "Pilot");
        }
    }

    #[test]
    fn reads_json() {
        let list = read(
            r#"{
              "schemaVersion": 1,
              "title": "Hyrule",
              "theme": { "name": "The Legend of Zelda", "search": "zelda" },
              "cards": [
                {
                  "name": "Sol Ring", "set": "TRC", "collectorNumber": 499,
                  "nickname": "The Triforce", "idea": "decided",
                  "wishes": [{ "name": "Triforce", "kind": "item", "aliases": ["Golden Power", " "] }],
                  "somethingNew": true
                },
                { "name": "Command Tower", "wishes": ["Hyrule Castle", { "name": "Lorule Castle", "kind": "building" }] },
                { "name": "Forest", "quantity": 0, "nickname": "Lost Woods" }
              ]
            }"#,
        )
        .unwrap();
        assert_eq!(list.title, "Hyrule");
        assert_eq!(list.theme.search_words(), "zelda");
        let ring = &list.cards[0];
        assert_eq!(ring.set.as_deref(), Some("trc"));
        assert_eq!(ring.collector_number.as_deref(), Some("499"));
        assert_eq!(ring.idea, Idea::Decided);
        assert_eq!(
            ring.wishes,
            [Wish {
                name: "Triforce".into(),
                kind: Some(WishKind::Item),
                aliases: vec!["Golden Power".into()],
            }]
        );
        assert_eq!(names(&list.cards[1].wishes), ["Hyrule Castle", "Lorule Castle"]);
        assert_eq!(list.cards[1].wishes[1].kind, None);
        assert_eq!(list.cards[2].quantity, 1);
        assert_eq!(names(&list.cards[2].wishes), ["Lost Woods"]);
    }

    #[test]
    fn reads_the_cards_alone() {
        let list = read(r#" [ { "name": "Sol Ring" } ]"#).unwrap();
        assert_eq!(list.cards, [WishCard::named("Sol Ring")]);
    }

    #[test]
    fn reads_a_card_list() {
        let list = read("Commander\n1 Erayo, Soratami Ascendant (SOK) 35\n\nLands\n12 Forest\nSol Ring\n").unwrap();
        let cards: Vec<_> = list
            .cards
            .iter()
            .map(|card| (card.name.as_str(), card.quantity))
            .collect();
        assert_eq!(
            cards,
            [("Erayo, Soratami Ascendant", 1), ("Forest", 12), ("Sol Ring", 1)]
        );
        assert_eq!(list.cards[0].set.as_deref(), Some("sok"));
    }

    #[test]
    fn says_what_is_wrong() {
        let message = |text: &str| read(text).unwrap_err().to_string();
        assert_eq!(message(" \n"), "There are no cards in this list");
        assert_eq!(message("Card Name\tNickname\n\t\n"), "There are no cards in this list");
        assert!(message(r#"{ "schemaVersion": 2, "cards": [] }"#).contains("newer version"));
        assert!(message(r#"{ "cards": [{ "nickname": "Link" }] }"#).contains("missing field `name`"));
    }

    #[test]
    fn finds_what_a_nickname_names() {
        let of = |nickname: &str| {
            wishes_of(nickname)
                .into_iter()
                .map(|wish| wish.name)
                .collect::<Vec<_>>()
        };
        assert_eq!(of("Ganondorf, King of Evil"), ["Ganondorf"]);
        assert_eq!(of("Morpha / Gyorg"), ["Morpha", "Gyorg"]);
        assert_eq!(of("Skull Kid // Majora's Wrath"), ["Skull Kid", "Majora's Wrath"]);
        assert_eq!(of("The Moon (falling)"), ["Moon"]);
        assert_eq!(of("Sage of Wind (Makar / Tulin)"), ["Sage of Wind", "Makar", "Tulin"]);
        assert_eq!(of("Theater of Shadows"), ["Theater of Shadows"]);
        assert_eq!(of("Link, Hero of Time / Link, Hero of Winds"), ["Link"]);
        assert!(of("  ").is_empty());
    }

    #[test]
    fn reads_how_settled_an_idea_is() {
        assert_eq!(idea("Locked"), Idea::Decided);
        assert_eq!(idea("Undecided"), Idea::Undecided);
        assert_eq!(idea("Not decided"), Idea::Undecided);
        assert_eq!(idea("Reconsider"), Idea::Undecided);
        assert_eq!(idea("Keep original art"), Idea::KeepOriginal);
        assert_eq!(idea(""), Idea::Undecided);
    }
}
