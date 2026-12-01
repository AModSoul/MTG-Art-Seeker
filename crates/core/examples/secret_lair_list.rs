//! Brings Secret Lair's list of product shots up to date: where on the store's image
//! server each drop MTGJSON lists has its picture. Run daily by
//! `.github/workflows/secret-lair.yml` against `secret-lair.json` on the `data` branch.
//!
//! ```sh
//! cargo run --release -p mtg-art-core --example secret_lair_list -- <secret-lair.json>
//! ```
//!
//! Reads the list at that path (or starts one), reads the store's page only for drops
//! it doesn't have yet, and writes it back. Exits 1 if any page couldn't be read; the
//! list is written either way, without them, so they're tried again next time.

use std::{path::PathBuf, process::ExitCode};

use mtg_art_core::{
    http::{Http, HttpConfig},
    secret_lair::{self, SecretLairList},
};

#[tokio::main]
async fn main() -> ExitCode {
    let Some(path) = std::env::args().nth(1).map(PathBuf::from) else {
        eprintln!("usage: secret_lair_list <secret-lair.json>");
        return ExitCode::from(2);
    };
    let list: SecretLairList = match std::fs::read(&path) {
        Ok(bytes) => match serde_json::from_slice(&bytes) {
            Ok(list) => list,
            Err(error) => {
                eprintln!("{} isn't a list of drops: {error}", path.display());
                return ExitCode::from(2);
            }
        },
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => SecretLairList::default(),
        Err(error) => {
            eprintln!("couldn't read {}: {error}", path.display());
            return ExitCode::from(2);
        }
    };
    let http = Http::new(HttpConfig::default()).expect("an HTTP client");
    let update = match secret_lair::update(&http, list, &secret_lair::today()).await {
        Ok(update) => update,
        Err(error) => {
            eprintln!("couldn't bring the list up to date: {error}");
            return ExitCode::FAILURE;
        }
    };

    let mut json = serde_json::to_string_pretty(&update.list).expect("the list as JSON");
    json.push('\n');
    let partial = path.with_extension("json.tmp");
    if let Err(error) = std::fs::write(&partial, json).and_then(|()| std::fs::rename(&partial, &path)) {
        eprintln!("couldn't write {}: {error}", path.display());
        return ExitCode::FAILURE;
    }

    let drops = update.list.data.len();
    let pictured = update.list.data.values().filter(|drop| drop.image.is_some()).count();
    println!(
        "{drops} drops, {pictured} with a picture; read {} pages, {} failed",
        update.read,
        update.failed.len()
    );
    for (drop, why) in &update.failed {
        eprintln!("  {drop}: {why}");
    }
    if update.failed.is_empty() {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}
