//! Cards saved as Scryfall's full card scan rather than as art: those a
//! Scryfall search the user wrote matches ([`Settings::full_card_query`]),
//! such as `border:borderless`, whose art runs to the card's edges. Either
//! always, or only for the faces MTGPics has no art of ([`FullCardMode`]).
//!
//! Scryfall answers whether a card matches. Before a run's jobs start, the
//! cards it knows already and the names of the lines it doesn't are asked
//! about together, a few dozen to a search ([`FullCards::precheck`]); a name
//! covers every printing of it, so a line resolved later needs no search of
//! its own. A card none of those covered, such as a misspelt name's, is asked
//! about on its own ([`FullCards::matches`]).

use std::{collections::HashSet, sync::Mutex};

use crate::{
    card::Card,
    engine::MAX_SEARCH_CARDS,
    http::Http,
    scryfall::{self, SearchOptions, Unique},
    settings::{FullCardMode, ScryfallImage, Settings, SourceMode},
    Error, Result,
};

/// The longest a search may be, in characters. Scryfall cuts a search off a
/// little past 1,000 characters, and then says its parentheses aren't closed.
const QUERY_BUDGET: usize = 950;

/// The run's answer to which cards get the full card scan.
pub(crate) struct FullCards {
    query: String,
    /// Whether a matching card skips MTGPics.
    skips_mtgpics: bool,
    /// The run's settings, changed to save Scryfall's full card scan, and to
    /// skip MTGPics when [`Self::skips_mtgpics`]: what a matching card is
    /// planned and saved with.
    settings: Settings,
    known: Mutex<Known>,
}

#[derive(Default)]
struct Known {
    /// Printings the query matches, by [`key`].
    matching: HashSet<String>,
    /// Printings asked about, by [`key`].
    checked_cards: HashSet<String>,
    /// Names asked about, in lower case: every printing of each was. Only
    /// that exact name is covered, as Scryfall's `!"…"` matches it, so a card
    /// a misspelt line found is asked about again.
    checked_names: HashSet<String>,
    /// What Scryfall said of the query when it wouldn't run it.
    rejected: Option<String>,
}

/// Something a search asks about: a printing, or every printing of a name.
/// Written without parentheses, which Scryfall allows twenty of in a search:
/// its `and` binds tighter than `or`, so a printing's two conditions need none.
#[derive(Debug, Clone, Copy)]
pub(crate) enum Term<'a> {
    Card(&'a Card),
    Name(&'a str),
}

impl Term<'_> {
    fn text(self) -> String {
        match self {
            Self::Card(card) => format!(
                "set:{} cn:\"{}\"",
                card.set.to_lowercase(),
                card.collector_number.replace('"', "")
            ),
            Self::Name(name) => scryfall::exact_name_query(name),
        }
    }
}

/// A printing, as its matches are kept: its set and collector number.
fn key(card: &Card) -> String {
    format!("{}/{}", card.set.to_lowercase(), card.collector_number)
}

impl FullCards {
    /// The rule `settings` asks for, if it's on: switched on, with a query.
    pub(crate) fn from_settings(settings: &Settings) -> Option<Self> {
        let query = settings.full_card_query.trim();
        let sources = match settings.full_card {
            FullCardMode::Off => return None,
            FullCardMode::Always => SourceMode::ScryfallOnly,
            // Scryfall's scan stands in for the art MTGPics doesn't have, even
            // when Scryfall isn't otherwise asked.
            FullCardMode::IfNoMtgpics => match settings.sources {
                SourceMode::MtgpicsOnly => SourceMode::MtgpicsThenScryfall,
                sources => sources,
            },
        };
        (!query.is_empty()).then(|| Self {
            query: query.to_owned(),
            skips_mtgpics: settings.full_card == FullCardMode::Always,
            settings: Settings {
                sources,
                scryfall_image: ScryfallImage::FullCard,
                ..settings.clone()
            },
            known: Mutex::default(),
        })
    }

    /// The settings a matching card is planned and saved with.
    pub(crate) fn settings(&self) -> &Settings {
        &self.settings
    }

    /// Whether a matching card skips MTGPics, and every copy the user found,
    /// for the scan; otherwise the scan only stands in for Scryfall's art.
    pub(crate) fn skips_mtgpics(&self) -> bool {
        self.skips_mtgpics
    }

    /// Asks Scryfall about `cards` and every printing of `names` at once, a
    /// few dozen to a search. Stops at the first search that fails: what it
    /// didn't cover is asked about card by card.
    pub(crate) async fn precheck(&self, http: &Http, cards: &[&Card], names: &[&str]) -> Result<()> {
        let mut seen = HashSet::new();
        let terms: Vec<Term> = cards
            .iter()
            .map(|card| Term::Card(card))
            .chain(names.iter().map(|name| Term::Name(name)))
            .filter(|term| {
                seen.insert(match term {
                    Term::Card(card) => key(card),
                    Term::Name(name) => format!("name:{}", name.to_lowercase()),
                })
            })
            .collect();
        // The search is `({query}) ({terms})`.
        let budget = QUERY_BUDGET.saturating_sub(self.query.len() + "() ()".len());
        for chunk in chunks(&terms, budget) {
            self.search(http, chunk).await?;
        }
        Ok(())
    }

    /// Whether the query matches `card`: as asked before, or asked now.
    pub(crate) async fn matches(&self, http: &Http, card: &Card) -> Result<bool> {
        if let Some(known) = self.answer(card)? {
            return Ok(known);
        }
        self.search(http, &[Term::Card(card)]).await?;
        Ok(self.answer(card)?.unwrap_or(false))
    }

    /// What's known of `card`: `None` if it hasn't been asked about.
    fn answer(&self, card: &Card) -> Result<Option<bool>> {
        let known = self.known.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(rejected) = &known.rejected {
            return Err(Error::Other(rejected.clone()));
        }
        let key = key(card);
        let covered = known.checked_cards.contains(&key)
            || known.checked_names.contains(&card.name.to_lowercase())
            || known.checked_names.contains(&card.front_name().to_lowercase());
        Ok(covered.then(|| known.matching.contains(&key)))
    }

    async fn search(&self, http: &Http, terms: &[Term<'_>]) -> Result<()> {
        let listed: Vec<String> = terms.iter().map(|term| term.text()).collect();
        let query = format!("({}) ({})", self.query, listed.join(" or "));
        let options = SearchOptions {
            unique: Unique::Prints,
            include_extras: true,
            by_release: None,
        };
        let results = match scryfall::search(http, &query, &options, MAX_SEARCH_CARDS).await {
            Ok(results) => results,
            Err(error) => {
                if is_rejection(&error) {
                    self.known.lock().unwrap_or_else(|p| p.into_inner()).rejected = Some(error.to_string());
                }
                return Err(error);
            }
        };
        // Cut short, the results may leave out printings of a name: those
        // are asked about one by one.
        let complete = results.total as usize <= results.cards.len();
        let mut known = self.known.lock().unwrap_or_else(|p| p.into_inner());
        known.matching.extend(results.cards.iter().map(key));
        for term in terms {
            match term {
                Term::Card(card) => {
                    known.checked_cards.insert(key(card));
                }
                Term::Name(name) if complete => {
                    known.checked_names.insert(name.to_lowercase());
                }
                Term::Name(_) => {}
            }
        }
        Ok(())
    }
}

/// Whether Scryfall refused the search itself, as it does a query it can't
/// read, rather than failing to answer it.
fn is_rejection(error: &Error) -> bool {
    matches!(error, Error::Status { status, .. } if (400..500).contains(status) && *status != 404 && *status != 429)
}

/// `terms` in runs whose text, joined with ` or `, is at most `budget`
/// characters; a term longer than that is a run of its own.
fn chunks<'t, 'a>(terms: &'t [Term<'a>], budget: usize) -> Vec<&'t [Term<'a>]> {
    let mut runs = Vec::new();
    let (mut start, mut length) = (0, 0);
    for (index, term) in terms.iter().enumerate() {
        let added = term.text().len() + if index > start { " or ".len() } else { 0 };
        if index > start && length + added > budget {
            runs.push(&terms[start..index]);
            start = index;
            length = term.text().len();
        } else {
            length += added;
        }
    }
    if start < terms.len() {
        runs.push(&terms[start..]);
    }
    runs
}

#[cfg(test)]
mod tests {
    use super::*;

    fn card(set: &str, number: &str) -> Card {
        serde_json::from_value(serde_json::json!({
            "name": "Lightning Bolt", "set": set, "collector_number": number,
        }))
        .unwrap()
    }

    #[test]
    fn names_a_printing_or_every_printing_of_a_name() {
        assert_eq!(Term::Card(&card("SLD", "1a")).text(), r#"set:sld cn:"1a""#);
        assert_eq!(Term::Name("Bolt \"the\" Bolt").text(), r#"!"Bolt \"the\" Bolt""#);
    }

    #[test]
    fn keeps_each_search_within_its_budget() {
        let cards: Vec<Card> = (1..=100).map(|n| card("sld", &n.to_string())).collect();
        let terms: Vec<Term> = cards.iter().map(Term::Card).collect();
        let runs = chunks(&terms, 200);
        assert!(runs.len() > 1);
        assert_eq!(runs.iter().map(|run| run.len()).sum::<usize>(), 100);
        for run in &runs {
            let text: Vec<String> = run.iter().map(|term| term.text()).collect();
            assert!(text.join(" or ").len() <= 200, "{}", text.join(" or "));
        }
        // One term past the budget is searched for alone.
        assert_eq!(chunks(&terms[..2], 5).len(), 2);
        assert!(chunks(&[], 200).is_empty());
    }

    #[test]
    fn is_off_without_the_switch_or_a_query() {
        let on = Settings {
            full_card: FullCardMode::Always,
            ..Settings::default()
        };
        let rule = FullCards::from_settings(&on).unwrap();
        assert!(rule.skips_mtgpics());
        assert_eq!(rule.settings().sources, SourceMode::ScryfallOnly);
        assert_eq!(rule.settings().scryfall_image, ScryfallImage::FullCard);
        assert!(FullCards::from_settings(&Settings::default()).is_none());
        let blank = Settings {
            full_card_query: "  ".into(),
            ..on
        };
        assert!(FullCards::from_settings(&blank).is_none());
    }

    #[test]
    fn asks_mtgpics_first_when_only_its_missing_art_is_replaced() {
        let rule = |sources| {
            FullCards::from_settings(&Settings {
                full_card: FullCardMode::IfNoMtgpics,
                sources,
                ..Settings::default()
            })
            .unwrap()
        };
        let first = rule(SourceMode::MtgpicsThenScryfall);
        assert!(!first.skips_mtgpics());
        assert_eq!(first.settings().sources, SourceMode::MtgpicsThenScryfall);
        assert_eq!(first.settings().scryfall_image, ScryfallImage::FullCard);
        // MTGPics alone still falls back to the scan.
        assert_eq!(
            rule(SourceMode::MtgpicsOnly).settings().sources,
            SourceMode::MtgpicsThenScryfall
        );
        assert_eq!(
            rule(SourceMode::ScryfallOnly).settings().sources,
            SourceMode::ScryfallOnly
        );
    }
}
