//! Secret Lair drops' product shots, from the drops' pages at Wizards' Secret Lair
//! store, and the list of where each one is.
//!
//! A drop's page names its product shot, on the store's image server. Rather than
//! have every copy of the app read every drop's page, a scheduled job
//! (`.github/workflows/secret-lair.yml`, running `examples/secret_lair_list.rs`)
//! keeps a list of them up to date, `secret-lair.json` on this repository's `data`
//! branch, reading only the pages of drops it doesn't have yet. The app takes each
//! drop's picture from the list, and reads a drop's page itself only when the list
//! doesn't have it yet or the picture has moved.

use std::{collections::BTreeMap, sync::LazyLock};

use regex::Regex;
use reqwest::Url;
use serde::{Deserialize, Serialize};

use crate::{
    decks::{mtgjson_file, ListedDeck},
    http::Http,
    Result,
};

/// How long a drop whose page named no picture waits before its page is read again.
const RECHECK_DAYS: i64 = 7;

/// How many pages in a row may fail before the job stops reading them: the store is
/// most likely refusing it, or down.
const FAILURES_IN_A_ROW: usize = 5;

/// `secret-lair.json`.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct SecretLairList {
    pub meta: ListMeta,
    /// Each drop, by MTGJSON's name for its deck's file.
    pub data: BTreeMap<String, ListedDrop>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ListMeta {
    /// When the drops last changed, `YYYY-MM-DD`.
    pub date: String,
    /// The version of MTGJSON's `DeckList` the drops were last taken from.
    pub mtgjson: Option<String>,
}

/// A drop, and where its product shot is.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ListedDrop {
    /// Its product id at the store.
    pub secret_lair_id: String,
    /// The product shot its page names; `None` when it names none.
    pub image: Option<String>,
    /// When its page was last read, `YYYY-MM-DD`.
    pub checked: String,
}

/// What [`update`] did.
#[derive(Debug, Clone)]
pub struct Update {
    pub list: SecretLairList,
    /// How many pages were read.
    pub read: usize,
    /// The drops whose pages couldn't be read, and why. They're left as they were.
    pub failed: Vec<(String, String)>,
}

/// Brings `list` up to date with MTGJSON's `DeckList` on `today` (`YYYY-MM-DD`):
/// reads the page of each drop it doesn't have, or has under another id, or whose
/// page named no picture a week or more ago, and leaves out drops MTGJSON no longer
/// lists.
pub async fn update(http: &Http, list: SecretLairList, today: &str) -> Result<Update> {
    let listed: crate::decks::MtgjsonFile<Vec<ListedDeck>> =
        serde_json::from_slice(&crate::decks::gunzip(&mtgjson_file(http, "DeckList").await?)?)?;
    let mtgjson = listed.meta.and_then(|meta| meta.version);
    let mut data = BTreeMap::new();
    let (mut read, mut failed, mut in_a_row) = (0, Vec::new(), 0);
    for deck in listed.data {
        let Some(id) = deck.source.as_deref().and_then(drop_id) else {
            continue;
        };
        let known = list.data.get(&deck.file_name);
        if let Some(known) = known.filter(|known| !needs_reading(known, &id, today)) {
            data.insert(deck.file_name, known.clone());
            continue;
        }
        if in_a_row >= FAILURES_IN_A_ROW {
            if let Some(known) = known {
                data.insert(deck.file_name.clone(), known.clone());
            }
            failed.push((deck.file_name, "not read: too many pages failed in a row".into()));
            continue;
        }
        read += 1;
        match read_page(http, &id).await {
            Ok(image) => {
                in_a_row = 0;
                let drop = ListedDrop {
                    secret_lair_id: id,
                    image,
                    checked: today.to_owned(),
                };
                data.insert(deck.file_name, drop);
            }
            Err(error) => {
                in_a_row += 1;
                if let Some(known) = known {
                    data.insert(deck.file_name.clone(), known.clone());
                }
                failed.push((deck.file_name, error.to_string()));
            }
        }
    }
    // Its date says when its drops last changed, so a day with nothing new changes nothing.
    let meta = if data == list.data {
        list.meta
    } else {
        ListMeta {
            date: today.to_owned(),
            mtgjson,
        }
    };
    Ok(Update {
        list: SecretLairList { meta, data },
        read,
        failed,
    })
}

/// Whether `known`'s page should be read again: it's another drop's now, or it named no
/// picture [`RECHECK_DAYS`] or more ago.
fn needs_reading(known: &ListedDrop, id: &str, today: &str) -> bool {
    if known.secret_lair_id != id {
        return true;
    }
    known.image.is_none()
        && match (days(&known.checked), days(today)) {
            (Some(checked), Some(today)) => today - checked >= RECHECK_DAYS,
            _ => true,
        }
}

/// The product shot drop `id`'s page at the store names; `None` if it has no page, or
/// it names none of the store's.
pub(crate) async fn read_page(http: &Http, id: &str) -> Result<Option<String>> {
    let endpoints = http.endpoints();
    // Redirected to the same address with the drop's name on the end.
    let page = format!("{}/us/product/{id}", endpoints.secret_lair);
    let Some(html) = http.get_text(&page).await? else {
        return Ok(None);
    };
    Ok(og_image(&html).filter(|picture| is_store_picture(picture, &endpoints.secret_lair_images)))
}

/// Whether `picture` is one of the store's, kept with its other pictures at `images`.
pub(crate) fn is_store_picture(picture: &str, images: &str) -> bool {
    match (Url::parse(picture), Url::parse(images)) {
        (Ok(picture), Ok(images)) => {
            picture.origin() == images.origin() && picture.path().starts_with("/public/assets/")
        }
        _ => false,
    }
}

/// A drop's product id at the store, from a link to its page there:
/// `https://secretlair.wizards.com/<region>/product/<id>`.
pub(crate) fn drop_id(source: &str) -> Option<String> {
    let url = Url::parse(source).ok()?;
    if url.host_str() != Some("secretlair.wizards.com") {
        return None;
    }
    let mut segments = url.path_segments()?;
    let (_region, product, id) = (segments.next()?, segments.next()?, segments.next()?);
    (product == "product" && !id.is_empty() && id.bytes().all(|b| b.is_ascii_digit())).then(|| id.to_owned())
}

static META_TAG: LazyLock<Regex> = LazyLock::new(|| Regex::new(r"(?i)<meta\b[^>]*>").unwrap());
static OG_IMAGE: LazyLock<Regex> = LazyLock::new(|| Regex::new(r#"(?i)\bproperty\s*=\s*["']og:image["']"#).unwrap());
static CONTENT: LazyLock<Regex> =
    LazyLock::new(|| Regex::new(r#"(?i)\bcontent\s*=\s*(?:"([^"]*)"|'([^']*)')"#).unwrap());

/// The address of the picture a page shows when it's shared, as its `og:image` gives it.
pub(crate) fn og_image(html: &str) -> Option<String> {
    META_TAG
        .find_iter(html)
        .map(|tag| tag.as_str())
        .filter(|tag| OG_IMAGE.is_match(tag))
        .find_map(|tag| {
            let found = CONTENT.captures(tag)?;
            found.get(1).or_else(|| found.get(2)).map(|value| value.as_str())
        })
        .map(|content| content.replace("&amp;", "&"))
}

/// Today's date, `YYYY-MM-DD`, in UTC.
pub fn today() -> String {
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs();
    let (year, month, day) = civil(i64::try_from(secs / 86_400).unwrap_or(0));
    format!("{year:04}-{month:02}-{day:02}")
}

/// Days since 1970-01-01 of a `YYYY-MM-DD` date.
fn days(date: &str) -> Option<i64> {
    let mut parts = date.splitn(3, '-').map(str::parse::<i64>);
    let (year, month, day) = (parts.next()?.ok()?, parts.next()?.ok()?, parts.next()?.ok()?);
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
        return None;
    }
    // Howard Hinnant's `days_from_civil`.
    let year = if month <= 2 { year - 1 } else { year };
    let era = year.div_euclid(400);
    let year_of_era = year - era * 400;
    let day_of_year = (153 * ((month + 9) % 12) + 2) / 5 + day - 1;
    let day_of_era = year_of_era * 365 + year_of_era / 4 - year_of_era / 100 + day_of_year;
    Some(era * 146_097 + day_of_era - 719_468)
}

/// The date `days` after 1970-01-01, as (year, month, day): Howard Hinnant's `civil_from_days`.
fn civil(days: i64) -> (i64, i64, i64) {
    let days = days + 719_468;
    let era = days.div_euclid(146_097);
    let day_of_era = days - era * 146_097;
    let year_of_era = (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_from_march = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_from_march + 2) / 5 + 1;
    let month = if month_from_march < 10 {
        month_from_march + 3
    } else {
        month_from_march - 9
    };
    let year = year_of_era + era * 400 + i64::from(month <= 2);
    (year, month, day)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fixture(name: &str) -> String {
        std::fs::read_to_string(format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap()
    }

    #[test]
    fn reads_a_drops_id_from_its_page_at_the_store() {
        assert_eq!(
            drop_id("https://secretlair.wizards.com/us/product/1256026").as_deref(),
            Some("1256026")
        );
        assert_eq!(
            drop_id("https://secretlair.wizards.com/us/product/615019/a-box-of-rocks").as_deref(),
            Some("615019")
        );
        assert_eq!(drop_id("https://secretlair.wizards.com/us/drops"), None);
        assert_eq!(drop_id("https://secretlair.wizards.com/us/product/rocks"), None);
        assert_eq!(drop_id("https://mtg.wiki/page/Secret_Lair/Drop_Series"), None);
    }

    #[test]
    fn takes_only_the_stores_own_pictures() {
        let images = "https://cdn-prod.scalefast.com";
        let picture = og_image(&fixture("secret_lair_product.html")).unwrap();
        assert_eq!(
            picture,
            "https://cdn-prod.scalefast.com/public/assets/user/10751401/image/bb6268a9416767e40ce3490e92042b94.png"
        );
        assert!(is_store_picture(&picture, images));
        assert!(!is_store_picture("https://example.com/public/assets/a.png", images));
        assert!(!is_store_picture(
            "https://cdn-prod.scalefast.com/private/a.png",
            images
        ));
        assert!(!is_store_picture("/public/assets/a.png", images));
        // Either quote, either order.
        let tag = r#"<head><meta content='https://x.test/a.png' property="og:image"></head>"#;
        assert_eq!(og_image(tag).as_deref(), Some("https://x.test/a.png"));
        assert_eq!(og_image("<head><title>Secret Lair</title></head>"), None);
    }

    #[test]
    fn reads_a_drops_page_again_only_when_its_id_changed_or_it_had_no_picture_a_week_ago() {
        let drop = |image: Option<&str>, checked: &str| ListedDrop {
            secret_lair_id: "1".into(),
            image: image.map(str::to_owned),
            checked: checked.into(),
        };
        assert!(!needs_reading(&drop(Some("a"), "2020-01-01"), "1", "2026-12-01"));
        assert!(needs_reading(&drop(Some("a"), "2026-12-01"), "2", "2026-12-01"));
        assert!(!needs_reading(&drop(None, "2026-11-25"), "1", "2026-12-01"));
        assert!(needs_reading(&drop(None, "2026-11-24"), "1", "2026-12-01"));
        assert!(needs_reading(&drop(None, "someday"), "1", "2026-12-01"));
    }

    #[test]
    fn counts_days_between_dates() {
        assert_eq!(days("1970-01-01"), Some(0));
        assert_eq!(days("2026-12-01").unwrap() - days("2026-11-20").unwrap(), 11);
        assert_eq!(days("2024-03-01").unwrap() - days("2024-02-28").unwrap(), 2);
        assert_eq!(days("2026-13-01"), None);
        for date in ["1970-01-01", "2000-02-29", "2026-12-01", "2100-03-01"] {
            let (year, month, day) = civil(days(date).unwrap());
            assert_eq!(format!("{year:04}-{month:02}-{day:02}"), date);
        }
        assert_eq!(today().len(), 10);
    }
}
