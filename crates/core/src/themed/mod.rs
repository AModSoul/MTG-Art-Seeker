//! Art for a themed deck: one where each card is reskinned as something from
//! a game, a show or a book.
//!
//! The user brings a [`wishlist`]: the deck's cards, and what each should
//! show. It becomes a [`board`], with a row for each picture the deck needs.
//! The rest of the app looks for a card's own art, by its artist; here the art
//! is of something else, so [`search`] looks for that instead, and [`save`]
//! keeps what the user picks without checking it's the card's.
//!
//! `docs/themed-decks.md` is the plan for all of it.

pub mod board;
pub mod save;
pub mod search;
pub mod wishlist;
