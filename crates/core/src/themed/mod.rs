//! Art for a themed deck: one where each card is reskinned as something from
//! a game, a show or a book.
//!
//! The user brings a [`wishlist`]: the deck's cards, and what each should
//! show. It becomes a [`board`], with a row for each picture the deck needs.
//! The rest of the app looks for a card's own art, by its artist; here the art
//! is of something else, so [`search`] looks for that instead in a window, and
//! [`find`] on the user's behalf, and [`save`] keeps what they pick without
//! checking it's the card's.
//!
//! `docs/themed-decks.md` is the plan for all of it.

pub mod board;
pub mod find;
pub mod save;
pub mod search;
pub mod wishlist;
mod young;

use serde::Serialize;
use ts_rs::TS;

use crate::manual::PageChoice;
use board::BoardRow;

/// What the app reports about an image the user saved for a themed deck.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(tag = "event", rename_all = "camelCase")]
#[ts(export)]
pub enum ThemedEvent {
    /// An image, or with `page`, the images of the page the user is on, are
    /// being fetched for `name`. Something else follows.
    Fetching {
        name: String,
        page: bool,
    },
    /// Saved: row `row` of board `board` is now `saved`.
    Saved {
        board: String,
        row: u32,
        saved: Box<BoardRow>,
    },
    /// The images of the page the user asked about, to choose from; `token`
    /// names them.
    Choose {
        token: u32,
        name: String,
        images: Vec<PageChoice>,
    },
    /// The page has no image large enough.
    NoImages,
    Failed {
        message: String,
    },
}
