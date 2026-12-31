//! What's been found for each deck's rows, for as long as the app runs.
//!
//! Searches overlap: one of a row goes on while its deck is searched, or the user
//! turns Safe Search on in the middle of either.

use std::collections::HashMap;

use tokio_util::sync::CancellationToken;

use super::{add, Candidate, FoundArt, Rest};

/// The pictures found for each row, by its deck's id and its place in it.
#[derive(Default)]
pub struct Kept {
    rows: HashMap<String, HashMap<u32, Row>>,
    /// Cancelled when Safe Search is next turned on.
    without: CancellationToken,
}

#[derive(Default)]
struct Row {
    art: Vec<Candidate>,
    /// What's left to find.
    rest: Rest,
}

/// What a search may find, as it was when it began.
#[derive(Debug, Clone)]
pub struct Allowed {
    nsfw: bool,
    /// Cancelled when Safe Search is turned on, if the search goes without it:
    /// nothing it finds is wanted any more.
    pub over: CancellationToken,
}

impl Kept {
    /// For a search that begins now, and finds what isn't safe for work if `nsfw`.
    pub fn allow(&self, nsfw: bool) -> Allowed {
        // Each its own, for one to be stopped alone.
        let over = if nsfw {
            self.without.child_token()
        } else {
            CancellationToken::new()
        };
        Allowed { nsfw, over }
    }

    /// Keeps what `search` found for a row, in place of what was before, and says
    /// how the board shows it; `None` if it isn't wanted any more.
    pub fn replace(&mut self, board: &str, row: u32, art: Vec<Candidate>, search: &Allowed) -> Option<Vec<FoundArt>> {
        if search.over.is_cancelled() {
            return None;
        }
        let shown = art.iter().map(FoundArt::from).collect();
        let rest = Rest::default();
        self.rows
            .entry(board.to_owned())
            .or_default()
            .insert(row, Row { art, rest });
        Some(shown)
    }

    /// The pictures found for a row so far, for `search` to find more than, and
    /// what's left to find: which is taken, until [`Self::extend`].
    pub fn so_far(&mut self, board: &str, row: u32, search: &Allowed) -> (Vec<Candidate>, Rest) {
        let Some(found) = self.row(board, row) else {
            return Default::default();
        };
        if !search.nsfw {
            found.art.retain(|art| !art.nsfw);
        }
        (found.art.clone(), std::mem::take(&mut found.rest))
    }

    /// Keeps `more`, which `search` found, as well as what was found for a row, which
    /// was `shown`. Says how the board shows them all, and where the new ones begin;
    /// `None` if they aren't wanted any more.
    pub fn extend(
        &mut self,
        board: &str,
        row: u32,
        shown: &[Candidate],
        more: Vec<Candidate>,
        rest: Rest,
        search: &Allowed,
    ) -> Option<(Vec<FoundArt>, usize)> {
        if search.over.is_cancelled() {
            return None;
        }
        // It may have been deleted.
        let Some(rows) = self.rows.get_mut(board) else {
            return Some((Vec::new(), 0));
        };
        // What was here may have gone when Safe Search was turned on.
        let found = rows.entry(row).or_default();
        let from = found.art.len();
        add(&mut found.art, more);
        // Another search may have put others in their place, and those that were
        // there are to be found again.
        if found.art.first().map(|art| art.id) == shown.first().map(|art| art.id) {
            found.rest = rest;
        }
        Some((found.art.iter().map(FoundArt::from).collect(), from))
    }

    /// The picture named `id` that was found for a row.
    pub fn get(&self, board: &str, row: u32, id: u32) -> Option<&Candidate> {
        self.rows.get(board)?.get(&row)?.art.iter().find(|art| art.id == id)
    }

    /// Forgets what was found by any search that could find what isn't safe for
    /// work, and stops those still going.
    pub fn turn_safe_search_on(&mut self) {
        std::mem::take(&mut self.without).cancel();
        for rows in self.rows.values_mut() {
            rows.retain(|_, row| {
                let before = row.art.len();
                row.art.retain(|art| !art.nsfw);
                if row.art.len() < before {
                    // Those that went are to be found again, if they're allowed again.
                    row.rest = Rest::default();
                }
                before == 0 || !row.art.is_empty()
            });
        }
    }

    /// Forgets a deck.
    pub fn forget(&mut self, board: &str) {
        self.rows.remove(board);
    }

    fn row(&mut self, board: &str, row: u32) -> Option<&mut Row> {
        self.rows.get_mut(board)?.get_mut(&row)
    }
}

#[cfg(test)]
mod tests {
    use super::super::FoundSite;
    use super::*;

    fn found(images: &[&str], nsfw: bool) -> Vec<Candidate> {
        images
            .iter()
            .map(|image| Candidate {
                image: (*image).into(),
                nsfw,
                ..Candidate::on(FoundSite::Danbooru)
            })
            .collect()
    }

    fn images(kept: &mut Kept, nsfw: bool) -> Vec<String> {
        let search = kept.allow(nsfw);
        let (art, _) = kept.so_far("deck", 0, &search);
        art.into_iter().map(|art| art.image).collect()
    }

    #[test]
    fn keeps_what_was_safe_when_safe_search_is_turned_on() {
        let mut kept = Kept::default();
        let safe = kept.allow(false);
        kept.replace("deck", 0, found(&["a", "b"], false), &safe).unwrap();
        let nsfw = kept.allow(true);
        let (shown, rest) = kept.so_far("deck", 0, &nsfw);
        let (all, from) = kept
            .extend("deck", 0, &shown, found(&["c"], true), rest, &nsfw)
            .unwrap();
        assert_eq!((all.len(), from), (3, 2));
        kept.replace("deck", 1, found(&["d"], true), &nsfw).unwrap();
        kept.replace("deck", 2, Vec::new(), &nsfw).unwrap();

        kept.turn_safe_search_on();
        assert_eq!(images(&mut kept, false), ["a", "b"]);
        assert!(kept.get("deck", 0, all[1].id).is_some());
        assert!(kept.get("deck", 0, all[2].id).is_none());
        assert!(kept.row("deck", 1).is_none());
        assert!(kept.row("deck", 2).is_some());
    }

    #[test]
    fn starts_over_for_a_row_that_lost_some() {
        let mut kept = Kept::default();
        let safe = kept.allow(false);
        kept.replace("deck", 0, found(&["a"], false), &safe).unwrap();
        kept.replace("deck", 1, found(&["b"], false), &safe).unwrap();
        let nsfw = kept.allow(true);
        let rest = || Rest {
            sites: HashMap::from([(FoundSite::Danbooru, Default::default())]),
            ..Rest::default()
        };
        kept.extend("deck", 0, &[], found(&["c"], true), rest(), &nsfw).unwrap();
        kept.row("deck", 0).unwrap().rest = rest();
        kept.row("deck", 1).unwrap().rest = rest();
        kept.turn_safe_search_on();
        assert!(kept.row("deck", 0).unwrap().rest.sites.is_empty());
        assert_eq!(kept.row("deck", 1).unwrap().rest.sites.len(), 1);
    }

    #[test]
    fn keeps_what_a_safe_search_finds_for_a_row_that_was_removed() {
        let mut kept = Kept::default();
        let safe = kept.allow(false);
        kept.replace("deck", 0, found(&["a"], false), &safe).unwrap();
        let (shown, _) = kept.so_far("deck", 0, &safe);
        let nsfw = kept.allow(true);
        kept.replace("deck", 0, found(&["b"], true), &nsfw).unwrap();
        kept.turn_safe_search_on();
        let (all, from) = kept
            .extend("deck", 0, &shown, found(&["c"], false), Rest::default(), &safe)
            .unwrap();
        assert_eq!((all.len(), from), (1, 0));
        assert!(kept.get("deck", 0, all[0].id).is_some());
    }

    #[test]
    fn drops_what_a_search_finds_after_safe_search_is_turned_on() {
        let mut kept = Kept::default();
        let safe = kept.allow(false);
        kept.replace("deck", 0, found(&["a"], false), &safe).unwrap();
        let nsfw = kept.allow(true);
        let (shown, _) = kept.so_far("deck", 0, &nsfw);
        kept.turn_safe_search_on();
        assert!(kept.replace("deck", 0, found(&["b"], true), &nsfw).is_none());
        assert!(kept
            .extend("deck", 0, &shown, found(&["c"], true), Rest::default(), &nsfw)
            .is_none());
        assert_eq!(images(&mut kept, true), ["a"]);
        // One that began with it on is still wanted, and one that began since.
        assert!(kept
            .extend("deck", 0, &shown, found(&["d"], false), Rest::default(), &safe)
            .is_some());
        let again = kept.allow(true);
        assert!(kept.replace("deck", 0, found(&["e"], true), &again).is_some());
        // And if one slips in as it's turned on, a search with it on has none of it.
        assert_eq!(images(&mut kept, false), [""; 0]);
    }

    #[test]
    fn says_which_are_new_whatever_took_the_others_place() {
        let mut kept = Kept::default();
        let safe = kept.allow(false);
        kept.replace("deck", 0, found(&["a"], false), &safe).unwrap();
        let (shown, _) = kept.so_far("deck", 0, &safe);
        let nsfw = kept.allow(true);
        kept.replace("deck", 0, found(&["b", "c"], true), &nsfw).unwrap();
        let (all, from) = kept
            .extend("deck", 0, &shown, found(&["d"], false), Rest::default(), &safe)
            .unwrap();
        let nsfw: Vec<bool> = all.iter().map(|art| art.nsfw).collect();
        assert_eq!((nsfw, from), (vec![true, true, false], 2));
        kept.forget("deck");
        let gone = kept.extend("deck", 0, &shown, found(&["e"], false), Rest::default(), &safe);
        assert_eq!(gone, Some((Vec::new(), 0)));
    }
}
