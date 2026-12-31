//! A themed deck as it's filled in: a row for each picture it needs, from a
//! [`super::wishlist`], kept on disk between sessions.

use std::{
    cmp::Reverse,
    path::{Path, PathBuf},
    time::SystemTime,
};

use serde::{Deserialize, Serialize};
use ts_rs::TS;

use super::{
    save::PickedArt,
    wishlist::{wishes_of, Idea, RowShape, Theme, Wish, WishCard, WishList},
};
use crate::{
    card::Card,
    card_anvil::{new_id, valid_id},
    carddb::{CardDb, NameQuery},
    engine::{ArtSource, SavedFile},
    faces::plan_faces,
    http::Http,
    list::parse_list,
    scryfall::{self, Identifier},
    settings::{default_settings_path, Printing, Settings, SourceMode},
    Error, Result,
};

/// A themed deck, and the art picked for it so far.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct Board {
    /// Names its file; see [`Boards`].
    pub id: String,
    pub title: String,
    pub theme: Theme,
    pub rows: Vec<BoardRow>,
}

/// One picture the deck needs: a card's, or one face's of a card whose faces
/// each have a picture.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct BoardRow {
    /// Which of the list's cards it's for, from 0: a card's faces share it.
    pub card: u32,
    /// The Magic card's name, as the list gives it.
    pub name: String,
    pub quantity: u32,
    /// `None` when neither the card data nor Scryfall knows the name.
    pub face: Option<RowFace>,
    pub nickname: String,
    pub from: String,
    pub idea: Idea,
    pub wishes: Vec<Wish>,
    pub notes: String,
    pub link: String,
    /// Who the list says made the art at `link`.
    pub artist: String,
    /// The shape of picture to look for.
    #[serde(default)]
    pub shape: RowShape,
    pub pick: Option<PickedArt>,
}

/// The printing, and which of its pictures, a [`BoardRow`] is for.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct RowFace {
    pub name: String,
    /// In upper case, as cards print it.
    pub set: String,
    pub number: String,
    /// See [`crate::faces::FacePlan::index`].
    pub index: u32,
    pub split_half: bool,
}

/// What the user can change of a [`BoardRow`]: whatever is given.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, TS)]
#[serde(default, rename_all = "camelCase")]
#[ts(export, optional_fields)]
pub struct RowEdit {
    pub nickname: Option<String>,
    pub idea: Option<Idea>,
    pub wishes: Option<Vec<Wish>>,
    pub shape: Option<RowShape>,
}

/// What the user can change of a [`Board`] itself: whatever is given.
#[derive(Debug, Clone, Default, PartialEq, Eq, Deserialize, TS)]
#[serde(default, rename_all = "camelCase")]
#[ts(export, optional_fields)]
pub struct BoardEdit {
    pub title: Option<String>,
    pub theme: Option<Theme>,
}

impl BoardRow {
    pub fn apply(&mut self, edit: RowEdit) {
        if let Some(nickname) = edit.nickname {
            nickname.trim().clone_into(&mut self.nickname);
        }
        if let Some(idea) = edit.idea {
            self.idea = idea;
        }
        if let Some(mut wishes) = edit.wishes {
            wishes.retain(|wish| !wish.name.trim().is_empty());
            self.wishes = wishes;
        }
        if let Some(shape) = edit.shape {
            self.shape = shape;
        }
    }

    /// Makes `art` the row's, even if it was to keep Magic's own.
    pub fn choose(&mut self, art: PickedArt) {
        self.pick = Some(art);
        if self.idea == Idea::KeepOriginal {
            self.idea = Idea::Undecided;
        }
    }

    /// The art picked for it, unless it keeps Magic's own after all: the pick
    /// is then only kept in case the user changes their mind.
    pub fn art(&self) -> Option<&PickedArt> {
        self.pick.as_ref().filter(|_| self.idea != Idea::KeepOriginal)
    }

    /// Whether it still needs art that could be found: it has a card to be for,
    /// and something to look for.
    pub fn is_wanting(&self) -> bool {
        self.face.is_some() && self.pick.is_none() && self.idea != Idea::KeepOriginal && !self.wishes.is_empty()
    }
}

/// Starts a board from `list`, with each card's printing looked up: in the
/// card data, and what that doesn't have, on Scryfall. A card neither knows
/// keeps its row. Fails if Scryfall can't be asked, since every such card would
/// look unknown.
pub async fn build(http: &Http, cards: Option<&CardDb>, settings: &Settings, list: WishList) -> Result<Board> {
    let found = look_up(http, cards, settings, &list.cards).await?;
    let rows = list
        .cards
        .into_iter()
        .zip(found)
        .zip(0..)
        .flat_map(|((card, printing), index)| rows_for(index, card, printing.as_ref()))
        .collect();
    Ok(Board {
        id: new_id(),
        title: list.title,
        theme: list.theme,
        rows,
    })
}

/// The printing that `line` names as a card list's line does, `Sol Ring` or
/// `Sol Ring (CMM) 350`: what [`Board::correct_card`] is given. `None` if there's
/// no such card.
pub async fn find_card(http: &Http, cards: Option<&CardDb>, settings: &Settings, line: &str) -> Result<Option<Card>> {
    let Some(card) = parse_list(line).cards.into_iter().next() else {
        return Ok(None);
    };
    let wanted = WishCard {
        set: card.set.map(|set| set.to_lowercase()),
        collector_number: card.number,
        ..WishCard::named(card.name)
    };
    Ok(look_up(http, cards, settings, &[wanted]).await?.pop().flatten())
}

/// The printing of each of `wanted`, in order.
async fn look_up(
    http: &Http,
    cards: Option<&CardDb>,
    settings: &Settings,
    wanted: &[WishCard],
) -> Result<Vec<Option<Card>>> {
    let mut found: Vec<Option<Card>> = wanted.iter().map(|card| find_local(cards?, settings, card)).collect();
    let missing: Vec<usize> = (0..wanted.len()).filter(|&at| found[at].is_none()).collect();
    let ids: Vec<Identifier> = missing.iter().map(|&at| identifier(&wanted[at])).collect();
    for (&at, card) in missing.iter().zip(scryfall::collection(http, &ids).await) {
        found[at] = match card {
            Some(card) => Some(card),
            // Maybe a misspelling, or a set that doesn't have it; or the
            // request for them all failed, and then this one says why.
            None => match scryfall::named_fuzzy(http, &wanted[at].name, None).await {
                // Scryfall's answer to what can't be a name.
                Err(Error::Status { status: 400 | 422, .. }) => None,
                card => card?,
            },
        };
    }
    Ok(found)
}

fn find_local(cards: &CardDb, settings: &Settings, wanted: &WishCard) -> Option<Card> {
    match (&wanted.set, &wanted.collector_number) {
        (Some(set), Some(number)) => cards.by_number(set, number).ok()?,
        (Some(set), None) => cards.by_name_in_set(&wanted.name, set).ok()?,
        (None, _) => {
            let query = NameQuery {
                unique_art: false,
                include_extras: false,
                newest_first: settings.printing == Printing::Newest,
            };
            let mut printings = cards.printings(&wanted.name, query).ok()?;
            let at = printings.iter().position(|card| !is_reversible(card)).unwrap_or(0);
            (!printings.is_empty()).then(|| printings.swap_remove(at))
        }
    }
}

fn identifier(wanted: &WishCard) -> Identifier {
    let name = wanted.name.clone();
    match (wanted.set.clone(), wanted.collector_number.clone()) {
        (Some(set), Some(collector_number)) => Identifier::SetNumber { set, collector_number },
        (Some(set), None) => Identifier::NameSet { name, set },
        (None, _) => Identifier::Name { name },
    }
}

/// Whether it's the same card on both sides, as some Secret Lair cards are:
/// there's only one card to find art for.
fn is_reversible(card: &Card) -> bool {
    card.layout == "reversible_card"
}

/// A row for each of the card's pictures. When its nickname names both faces
/// (`Skull Kid // Majora's Wrath`), each row gets its own.
fn rows_for(index: u32, card: WishCard, printing: Option<&Card>) -> Vec<BoardRow> {
    // A split card's halves each get art here, wherever a run gets Magic's.
    let settings = Settings {
        sources: SourceMode::MtgpicsThenScryfall,
        ..Settings::default()
    };
    let faces: Vec<Option<RowFace>> = match printing {
        Some(printing) => plan_faces(printing, &settings)
            .into_iter()
            .take(if is_reversible(printing) { 1 } else { usize::MAX })
            .map(|face| {
                Some(RowFace {
                    split_half: face.is_split_half(),
                    index: u32::try_from(face.index).unwrap_or_default(),
                    name: face.name,
                    set: printing.set.to_uppercase(),
                    number: printing.collector_number.clone(),
                })
            })
            .collect(),
        None => vec![None],
    };
    let nicknames: Vec<&str> = card.nickname.split(" // ").collect();
    let own_nickname = faces.len() > 1 && nicknames.len() == faces.len();
    // Wishes the list spelled out are for the whole card.
    let named = |wishes: &[Wish], name: &str| wishes.iter().any(|wish| wish.name.eq_ignore_ascii_case(name));
    let both = wishes_of(&card.nickname);
    let own_wishes =
        own_nickname && card.wishes.len() == both.len() && card.wishes.iter().all(|wish| named(&both, &wish.name));
    faces
        .into_iter()
        .enumerate()
        .map(|(at, face)| BoardRow {
            card: index,
            name: card.name.clone(),
            quantity: card.quantity,
            face,
            nickname: if own_nickname {
                nicknames[at].trim()
            } else {
                &card.nickname
            }
            .to_owned(),
            from: card.from.clone(),
            idea: card.idea,
            wishes: if own_wishes {
                let own = wishes_of(nicknames[at]);
                let wishes = card.wishes.iter().filter(|wish| named(&own, &wish.name));
                wishes.cloned().collect()
            } else {
                card.wishes.clone()
            },
            notes: card.notes.clone(),
            link: card.link.clone(),
            artist: card.artist.clone(),
            shape: card.shape,
            pick: None,
        })
        .collect()
}

impl Board {
    pub fn apply(&mut self, edit: BoardEdit) {
        if let Some(title) = edit.title {
            title.trim().clone_into(&mut self.title);
        }
        if let Some(theme) = edit.theme {
            self.theme = theme;
        }
    }

    /// Makes `printing` the card of row `at`, whose name no card had. If the
    /// card has other faces with pictures of their own, their rows go at the
    /// end: a row is known by its place, so none may move.
    pub fn correct_card(&mut self, at: usize, printing: &Card) -> Result<()> {
        let row = self
            .rows
            .get(at)
            .filter(|row| row.face.is_none())
            .ok_or_else(|| Error::Other("That row has its card already".into()))?
            .clone();
        let card = WishCard {
            name: printing.name.clone(),
            set: None,
            collector_number: None,
            quantity: row.quantity,
            nickname: row.nickname,
            from: row.from,
            idea: row.idea,
            wishes: row.wishes,
            notes: row.notes,
            link: row.link,
            artist: row.artist,
            shape: row.shape,
        };
        let mut rows = rows_for(row.card, card, Some(printing)).into_iter();
        if let Some(first) = rows.next() {
            self.rows[at] = first;
        }
        self.rows.extend(rows);
        Ok(())
    }

    /// The rows with each card's together, in the list's order: a corrected
    /// card's other faces are at the end.
    fn by_card(&self) -> Vec<&BoardRow> {
        let mut rows: Vec<&BoardRow> = self.rows.iter().collect();
        rows.sort_by_key(|row| row.card);
        rows
    }

    /// The picked art as a run reports what it saved, a job for each card,
    /// for [`crate::card_anvil::manifest`].
    pub fn saved_files(&self) -> Vec<Vec<SavedFile>> {
        let mut jobs: Vec<(u32, Vec<SavedFile>)> = Vec::new();
        for row in self.by_card() {
            let (Some(face), Some(pick)) = (&row.face, row.art()) else {
                continue;
            };
            let file = SavedFile {
                path: pick.path.clone(),
                face: face.name.clone(),
                face_index: face.index,
                source: ArtSource::Web,
                set: face.set.clone(),
                number: face.number.clone(),
                artist: pick.artist.clone(),
                size: pick.size,
                page: pick.page.clone(),
                site: None,
                split_half: face.split_half,
                whole_card: false,
                url: pick.url.clone(),
                // It isn't the printing's art, so it doesn't have its id.
                illustration: None,
            };
            match jobs.last_mut() {
                Some((card, files)) if *card == row.card => files.push(file),
                _ => jobs.push((row.card, vec![file])),
            }
        }
        jobs.into_iter().map(|(_, files)| files).collect()
    }

    /// Who made each picked picture and where it's from, a line each.
    pub fn credits(&self) -> String {
        let mut credits = String::new();
        for row in self.by_card() {
            let Some(pick) = row.art() else { continue };
            credits += row.face.as_ref().map_or(&row.name, |face| &face.name);
            if !row.nickname.is_empty() {
                credits += &format!(" as {}", row.nickname);
            }
            credits += ": ";
            credits += match pick.artist.as_str() {
                "" => "artist unknown",
                artist => artist,
            };
            if let Some(from) = pick.page.as_ref().or(pick.url.as_ref()) {
                credits += &format!(", {from}");
            }
            credits.push('\n');
        }
        credits
    }
}

// --- On disk ----------------------------------------------------------------

/// The boards kept in a folder, a JSON file each.
#[derive(Debug, Clone)]
pub struct Boards {
    dir: PathBuf,
}

/// What a list of boards shows of one.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct BoardSummary {
    pub id: String,
    pub title: String,
    pub rows: u32,
    pub picked: u32,
}

/// The folder boards are kept in, beside the settings.
pub fn default_boards_dir() -> Option<PathBuf> {
    Some(default_settings_path()?.parent()?.join("themed"))
}

impl Boards {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    /// Every board, the last changed first. A file that isn't one is left out.
    pub fn list(&self) -> Vec<BoardSummary> {
        let Ok(files) = std::fs::read_dir(&self.dir) else {
            return Vec::new();
        };
        let mut boards: Vec<(SystemTime, BoardSummary)> = files
            .filter_map(|file| {
                let path = file.ok()?.path();
                let id = path.file_name()?.to_str()?.strip_suffix(".json")?;
                let board = self.load(id).ok()?;
                let changed = path.metadata().and_then(|file| file.modified()).ok()?;
                let count = |rows: usize| u32::try_from(rows).unwrap_or(u32::MAX);
                Some((
                    changed,
                    BoardSummary {
                        rows: count(board.rows.len()),
                        picked: count(board.rows.iter().filter(|row| row.art().is_some()).count()),
                        id: board.id,
                        title: board.title,
                    },
                ))
            })
            .collect();
        boards.sort_by_key(|(changed, _)| Reverse(*changed));
        boards.into_iter().map(|(_, board)| board).collect()
    }

    pub fn load(&self, id: &str) -> Result<Board> {
        let board: Board = serde_json::from_slice(&std::fs::read(self.path(id)?)?)?;
        // A copied file would otherwise save over the one it was copied from.
        Ok(Board {
            id: id.to_owned(),
            ..board
        })
    }

    /// Written through a temporary file, so closing the app midway doesn't
    /// lose the board.
    pub fn save(&self, board: &Board) -> Result<()> {
        let path = self.path(&board.id)?;
        std::fs::create_dir_all(&self.dir)?;
        let part = path.with_extension("json.part");
        std::fs::write(&part, serde_json::to_vec_pretty(board)?)?;
        Ok(std::fs::rename(part, path)?)
    }

    /// Forgets a board. The art saved for it stays.
    pub fn delete(&self, id: &str) -> Result<()> {
        Ok(std::fs::remove_file(self.path(id)?)?)
    }

    fn path(&self, id: &str) -> Result<PathBuf> {
        if !valid_id(id) {
            return Err(Error::Other(format!("{id:?} can't name a board")));
        }
        Ok(Path::new(&self.dir).join(format!("{id}.json")))
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::{imagesize::ImageSize, themed::wishlist::WishKind};

    fn printing(name: &str, faces: &[&str]) -> Card {
        let faces: Vec<_> = faces
            .iter()
            .map(|name| json!({ "name": name, "image_uris": {} }))
            .collect();
        serde_json::from_value(json!({
            "id": "1",
            "name": name,
            "set": "fin",
            "collector_number": "221",
            "layout": if faces.is_empty() { "normal" } else { "transform" },
            "type_line": "Creature",
            "image_uris": {},
            "card_faces": faces,
        }))
        .unwrap()
    }

    fn wish(name: &str, nickname: &str) -> WishCard {
        WishCard {
            nickname: nickname.into(),
            wishes: wishes_of(nickname),
            ..WishCard::named(name)
        }
    }

    fn rows(card: WishCard, printing: Option<&Card>) -> Vec<BoardRow> {
        rows_for(0, card, printing)
    }

    fn picked(mut row: BoardRow, artist: &str) -> BoardRow {
        row.pick = Some(PickedArt {
            path: format!(r"C:\art\{}.png", row.name),
            artist: artist.into(),
            url: Some("https://cdn.example.com/1.png".into()),
            page: Some("https://example.com/art/1".into()),
            size: Some(ImageSize {
                width: 3000,
                height: 2200,
            }),
            print: None,
            version: 1,
            bytes: None,
        });
        row
    }

    #[test]
    fn gives_each_face_its_own_nickname() {
        let kefka = printing("Kefka // Ruin", &["Kefka", "Ruin"]);
        let rows = rows(wish("Kefka // Ruin", "Skull Kid // Majora's Wrath"), Some(&kefka));
        let got: Vec<_> = rows
            .iter()
            .map(|row| {
                (
                    row.nickname.as_str(),
                    row.wishes[0].name.as_str(),
                    row.face.clone().unwrap(),
                )
            })
            .collect();
        assert_eq!(got.len(), 2);
        assert_eq!((got[0].0, got[0].1), ("Skull Kid", "Skull Kid"));
        assert_eq!((got[1].0, got[1].1), ("Majora's Wrath", "Majora's Wrath"));
        assert_eq!((got[1].2.name.as_str(), got[1].2.index), ("Ruin", 1));
        assert_eq!((got[1].2.set.as_str(), got[1].2.number.as_str()), ("FIN", "221"));
    }

    #[test]
    fn gives_each_face_what_the_list_says_of_its_wish() {
        let kefka = printing("Kefka // Ruin", &["Kefka", "Ruin"]);
        let mut card = wish("Kefka // Ruin", "Skull Kid // Majora's Wrath");
        for wish in &mut card.wishes {
            wish.kind = Some(WishKind::Character);
        }
        let wishes: Vec<_> = rows(card.clone(), Some(&kefka))
            .into_iter()
            .map(|row| row.wishes)
            .collect();
        assert_eq!(wishes, [[card.wishes[0].clone()], [card.wishes[1].clone()]]);
    }

    #[test]
    fn needs_a_picture_for_each_half_of_a_split_card() {
        let fire = Card {
            layout: "split".into(),
            illustration_id: Some("art".into()),
            ..printing("Fire // Ice", &["Fire", "Ice"])
        };
        let rows = rows(wish("Fire // Ice", "Din's Fire // Ice Arrow"), Some(&fire));
        let halves: Vec<_> = rows
            .iter()
            .map(|row| (row.nickname.as_str(), row.face.as_ref().unwrap().split_half))
            .collect();
        assert_eq!(halves, [("Din's Fire", true), ("Ice Arrow", true)]);
    }

    #[test]
    fn shares_what_is_for_the_whole_card() {
        let kefka = printing("Kefka // Ruin", &["Kefka", "Ruin"]);
        // One nickname for both, and wishes the list spelled out.
        for card in [
            wish("Kefka // Ruin", "Skull Kid"),
            WishCard {
                wishes: vec![Wish::named("Skull Kid")],
                ..wish("Kefka // Ruin", "Kid // Wrath")
            },
        ] {
            let rows = rows(card, Some(&kefka));
            assert!(rows.iter().all(|row| row.wishes == [Wish::named("Skull Kid")]));
        }
        // On a card with one picture, both names are things to look for.
        let ring = printing("Sol Ring", &[]);
        let rows = rows(wish("Sol Ring", "Morpha // Gyorg"), Some(&ring));
        assert_eq!((rows.len(), rows[0].wishes.len()), (1, 2));
        assert_eq!(rows[0].nickname, "Morpha // Gyorg");
    }

    #[test]
    fn needs_one_picture_for_the_same_card_on_both_sides() {
        let flux = Card {
            layout: "reversible_card".into(),
            ..printing("Essence Flux // Essence Flux", &["Essence Flux", "Essence Flux"])
        };
        assert_eq!(rows(wish("Essence Flux", "Warp"), Some(&flux)).len(), 1);
    }

    #[test]
    fn keeps_a_card_nobody_knows() {
        let rows = rows(wish("Sol Rign", "Triforce"), None);
        assert_eq!((rows.len(), rows[0].face.clone()), (1, None));
        assert_eq!(rows[0].name, "Sol Rign");
    }

    #[test]
    fn changes_only_what_an_edit_gives() {
        let mut row = rows(wish("Sol Ring", "Triforce"), None).remove(0);
        row.apply(RowEdit {
            nickname: Some(" Tingle Tuner ".into()),
            ..RowEdit::default()
        });
        assert_eq!((row.nickname.as_str(), row.wishes.len()), ("Tingle Tuner", 1));
        row.apply(RowEdit {
            idea: Some(Idea::KeepOriginal),
            wishes: Some(vec![Wish::named(" "), Wish::named("Tuner")]),
            ..RowEdit::default()
        });
        assert_eq!(
            (row.idea, row.wishes.as_slice()),
            (Idea::KeepOriginal, &[Wish::named("Tuner")][..])
        );
        assert_eq!(row.nickname, "Tingle Tuner");
    }

    #[test]
    fn hands_over_and_credits_only_what_was_picked() {
        let kefka = printing("Kefka // Ruin", &["Kefka", "Ruin"]);
        let ring = printing("Sol Ring", &[]);
        let mut all: Vec<BoardRow> = rows_for(0, wish("Kefka // Ruin", "Kid // Wrath"), Some(&kefka))
            .into_iter()
            .map(|row| picked(row, "Jane Doe"))
            .collect();
        all.extend(rows_for(1, wish("Forest", "Lost Woods"), Some(&ring)));
        all.push(picked(rows_for(2, wish("Sol Ring", ""), Some(&ring)).remove(0), ""));
        // Picked, and then not wanted after all.
        let mut swamp = picked(rows_for(3, wish("Swamp", ""), Some(&ring)).remove(0), "Jane Doe");
        swamp.idea = Idea::KeepOriginal;
        all.push(swamp.clone());
        let board = Board {
            rows: all,
            ..Board::default()
        };
        let files = board.saved_files();
        assert_eq!(files.iter().map(Vec::len).collect::<Vec<_>>(), [2, 1]);
        assert_eq!((files[0][1].face.as_str(), files[0][1].face_index), ("Ruin", 1));
        assert_eq!(files[0][0].artist, "Jane Doe");
        assert_eq!(
            board.credits(),
            "Kefka as Kid: Jane Doe, https://example.com/art/1\n\
             Ruin as Wrath: Jane Doe, https://example.com/art/1\n\
             Sol Ring: artist unknown, https://example.com/art/1\n"
        );
        // Art saved for it since is wanted.
        let art = swamp.pick.clone().unwrap();
        swamp.choose(art.clone());
        assert_eq!((swamp.art(), swamp.idea), (Some(&art), Idea::Undecided));
    }

    #[test]
    fn keeps_boards_on_disk() {
        let dir = tempfile::tempdir().unwrap();
        let boards = Boards::new(dir.path().join("themed"));
        assert!(boards.list().is_empty());

        let ring = printing("Sol Ring", &[]);
        let board = Board {
            id: "one".into(),
            title: "Hyrule".into(),
            theme: Theme::default(),
            rows: vec![picked(
                rows(wish("Sol Ring", "Triforce"), Some(&ring)).remove(0),
                "Jane Doe",
            )],
        };
        boards.save(&board).unwrap();
        assert_eq!(boards.load("one").unwrap(), board);
        std::fs::write(dir.path().join("themed/broken.json"), "{").unwrap();
        assert_eq!(
            boards.list(),
            [BoardSummary {
                id: "one".into(),
                title: "Hyrule".into(),
                rows: 1,
                picked: 1,
            }]
        );
        boards.delete("one").unwrap();
        assert!(boards.list().is_empty());
        for id in ["../settings", "", r"a\b", "a/b"] {
            assert!(boards.load(id).unwrap_err().to_string().contains("can't name a board"));
        }
    }
}
