//! The parts of a Scryfall card object this app reads.
//! See <https://scryfall.com/docs/api/cards>.
//!
//! Cards are written back out, with only these fields, by the local card
//! database ([`crate::carddb`]).

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct Card {
    #[serde(default)]
    pub id: String,
    pub name: String,
    #[serde(default)]
    pub layout: String,
    #[serde(default)]
    pub set: String,
    #[serde(default)]
    pub set_name: String,
    #[serde(default)]
    pub set_type: String,
    #[serde(default)]
    pub collector_number: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub released_at: Option<String>,
    /// The name a crossover printing shows instead of its own — "Megatron" on
    /// a Secret Lair Blightsteel Colossus — which some deck sites export.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flavor_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artist: Option<String>,
    /// Which artwork this printing has; reprints of one art share it.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub illustration_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub type_line: Option<String>,
    #[serde(default)]
    pub full_art: bool,
    #[serde(default)]
    pub oversized: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image_uris: Option<ImageUris>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub card_faces: Vec<CardFace>,
    /// The cards this one names or makes: its tokens and emblems, the pieces
    /// of a meld, cards it mentions… and often itself.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub all_parts: Vec<RelatedPart>,
}

/// One of [`Card::all_parts`].
#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct RelatedPart {
    /// The related card's Scryfall id.
    pub id: String,
    /// `token`, `meld_part`, `meld_result` or `combo_piece`.
    #[serde(default)]
    pub component: String,
    pub name: String,
    #[serde(default)]
    pub type_line: String,
}

impl RelatedPart {
    /// Whether this is a token or an emblem the card makes. Scryfall calls
    /// emblems combo pieces, as it does the card itself and cards it mentions.
    pub fn is_token(&self) -> bool {
        self.component == "token" || self.type_line.starts_with("Emblem")
    }
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct CardFace {
    pub name: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub flavor_name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub artist: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub illustration_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub type_line: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub image_uris: Option<ImageUris>,
}

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ImageUris {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub art_crop: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub png: Option<String>,
}

impl Card {
    /// `Name (SET) 123` — how a card is shown, and a line the list parser reads back.
    pub fn label(&self) -> String {
        format!("{} ({}) {}", self.name, self.set.to_uppercase(), self.collector_number)
    }

    /// The name on the card's front: the first face's for a card with several.
    pub fn front_name(&self) -> &str {
        self.card_faces.first().map_or(&self.name, |face| &face.name)
    }

    /// Whether each face carries its own image (transform, modal double-faced,
    /// reversible…), rather than the card having one image for all of it
    /// (split, adventure, flip).
    pub fn has_face_images(&self) -> bool {
        self.card_faces.len() >= 2 && self.card_faces.iter().all(|face| face.image_uris.is_some())
    }

    /// The artwork of one of the card's images, numbered as
    /// [`crate::faces::FacePlan::index`] numbers them.
    pub fn illustration(&self, image: usize) -> Option<&str> {
        if self.has_face_images() {
            self.card_faces.get(image)?.illustration_id.as_deref()
        } else {
            self.front_illustration()
        }
    }

    /// Scryfall's art crop of one of the card's images, numbered as
    /// [`crate::faces::FacePlan::index`] numbers them.
    pub fn art_crop(&self, image: usize) -> Option<&str> {
        let uris = if self.has_face_images() {
            self.card_faces.get(image)?.image_uris.as_ref()
        } else {
            self.image_uris.as_ref()
        };
        uris?.art_crop.as_deref()
    }

    /// The artwork on the card's front, for telling reprints of one art apart
    /// from new art.
    pub fn front_illustration(&self) -> Option<&str> {
        self.illustration_id
            .as_deref()
            .or_else(|| self.card_faces.first()?.illustration_id.as_deref())
    }

    /// The tokens and emblems this card makes. A token or emblem makes none:
    /// its parts are the cards that make it, and the emblems of cards that
    /// make tokens like it.
    pub fn related_tokens(&self) -> impl Iterator<Item = &RelatedPart> {
        let parts = if self.is_token() { &[][..] } else { &self.all_parts[..] };
        parts.iter().filter(move |part| part.is_token() && part.id != self.id)
    }

    /// Whether this is a token or an emblem.
    pub fn is_token(&self) -> bool {
        matches!(self.layout.as_str(), "token" | "double_faced_token" | "emblem")
    }

    /// What Scryfall's searches leave out unless asked for extras: tokens,
    /// emblems, planes and schemes, art series, oversized cards, and
    /// memorabilia such as championship decks.
    pub fn is_extra(&self) -> bool {
        matches!(
            self.layout.as_str(),
            "token" | "double_faced_token" | "emblem" | "art_series" | "planar" | "scheme" | "vanguard"
        ) || matches!(self.set_type.as_str(), "token" | "memorabilia" | "minigame")
            || self.oversized
    }
}

/// A page of a Scryfall list, such as search results.
#[derive(Debug, Deserialize)]
pub struct CardList {
    #[serde(default)]
    pub data: Vec<Card>,
    #[serde(default)]
    pub has_more: bool,
    #[serde(default)]
    pub next_page: Option<String>,
    #[serde(default)]
    pub total_cards: Option<u32>,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture_card(name: &str) -> Card {
        let jsonl = include_str!("../tests/fixtures/default_cards.jsonl");
        jsonl
            .lines()
            .filter(|line| !line.trim().is_empty())
            .map(|line| serde_json::from_str::<Card>(line).unwrap())
            .find(|card| card.name == name)
            .unwrap()
    }

    fn names<'a>(parts: impl Iterator<Item = &'a RelatedPart>) -> Vec<&'a str> {
        parts.map(|part| part.name.as_str()).collect()
    }

    #[test]
    fn finds_the_tokens_and_emblems_a_card_makes() {
        // Not the card itself, nor the cards it's a combo piece with.
        assert_eq!(
            names(fixture_card("Karn, Scion of Urza").related_tokens()),
            ["Construct"]
        );
        assert_eq!(
            names(fixture_card("Elspeth, Knight-Errant").related_tokens()),
            ["Elspeth, Knight-Errant Emblem", "Soldier"]
        );
        // Poison counters aren't tokens.
        assert!(fixture_card("Blightsteel Colossus").related_tokens().next().is_none());
        // A token names itself, the cards that make it, and the emblems of
        // cards that make its kind, but makes nothing.
        assert!(fixture_card("Construct").related_tokens().next().is_none());
        assert!(fixture_card("Soldier").all_parts.iter().any(RelatedPart::is_token));
        assert!(fixture_card("Soldier").related_tokens().next().is_none());
        assert!(fixture_card("Elspeth, Knight-Errant Emblem")
            .related_tokens()
            .next()
            .is_none());
    }
}
