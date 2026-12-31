//! End-to-end runs against mock Scryfall, MTGPics and image servers.

use std::{
    path::{Path, PathBuf},
    sync::Mutex,
    time::Duration,
};

use mtg_art_core::{
    carddb::{CardData, CardDb},
    decks::Decks,
    engine::{run, ArtSource, JobStatus, Local, RunEvent, RunInput, RunSummary},
    history::{FoundByHand, History},
    http::{Endpoints, Http, HttpConfig},
    known, manual,
    mtgpics::Artists,
    scryfall::{search, SearchOptions, Unique},
    secret_lair::{self, ListMeta, ListedDrop, SecretLairList},
    settings::{FullCardMode, Settings, SourceMode, TokenImport},
    themed::{
        board::{self, Board, BoardRow},
        find::{self, Candidate, Finder, FoundArt, FoundSite, FullArt},
        save::ArtShape,
        wishlist::{self, RowShape, Theme},
    },
};
use serde_json::{json, Value};
use tokio::sync::oneshot;
use tokio_util::sync::CancellationToken;
use wiremock::{
    matchers::{body_partial_json, header, method, path, path_regex, query_param, query_param_contains},
    Mock, MockServer, ResponseTemplate,
};

const JPEG: &[u8] = &[0xFF, 0xD8, 0xFF, 0xE0, 0, 0, 0, 0];
const PNG: &[u8] = b"\x89PNG\r\n\x1a\n";

struct Servers {
    scryfall: MockServer,
    mtgpics: MockServer,
    cdn: MockServer,
    cardtrader: MockServer,
    secret_lair: MockServer,
}

impl Servers {
    async fn start() -> Self {
        Self {
            scryfall: MockServer::start().await,
            mtgpics: MockServer::start().await,
            cdn: MockServer::start().await,
            cardtrader: MockServer::start().await,
            secret_lair: MockServer::start().await,
        }
    }

    fn http(&self) -> Http {
        Http::new(self.http_config()).unwrap()
    }

    fn http_config(&self) -> HttpConfig {
        HttpConfig {
            endpoints: Endpoints {
                scryfall_api: self.scryfall.uri(),
                mtgpics: self.mtgpics.uri(),
                edhrec: self.cdn.uri(),
                mtgjson: self.cdn.uri(),
                box_images: self.cdn.uri(),
                cardtrader: self.cardtrader.uri(),
                secret_lair: self.secret_lair.uri(),
                secret_lair_images: self.cdn.uri(),
                secret_lair_list: format!("{}/secret-lair.json", self.cdn.uri()),
                danbooru: format!("{}/danbooru", self.cdn.uri()),
                danbooru_nsfw: format!("{}/danbooru-nsfw", self.cdn.uri()),
                safebooru: format!("{}/safebooru", self.cdn.uri()),
                wallhaven: format!("{}/wallhaven", self.cdn.uri()),
                deviantart: format!("{}/deviantart", self.cdn.uri()),
                bluesky: format!("{}/bluesky", self.cdn.uri()),
                brave: format!("{}/brave", self.cdn.uri()),
            },
            max_attempts: 3,
            retry_delay: Duration::from_millis(5),
            rate_limited_wait: Duration::from_millis(5),
            mtgpics_spacing: Duration::from_millis(1),
            cardtrader_spacing: Duration::from_millis(1),
            search_spacing: Duration::from_millis(1),
            secret_lair_spacing: Duration::from_millis(1),
        }
    }

    /// [`Self::http`], with one site's searches on a server of their own: a site
    /// is known by its host.
    fn http_with(&self, change: impl FnOnce(&mut HttpConfig)) -> Http {
        let mut config = self.http_config();
        change(&mut config);
        Http::new(config).unwrap()
    }

    /// A card from the fixtures, its Scryfall image links pointed at the mock CDN.
    fn card(&self, name_prefix: &str) -> Value {
        let fixture: Value = serde_json::from_str(include_str!("fixtures/collection.json")).unwrap();
        let card = fixture["data"]
            .as_array()
            .unwrap()
            .iter()
            .find(|c| c["name"].as_str().unwrap().starts_with(name_prefix))
            .unwrap();
        serde_json::from_str(&card.to_string().replace("https://cards.scryfall.io", &self.cdn.uri())).unwrap()
    }

    async fn mtgpics_page(&self, card_ref: &str, html: Vec<u8>) {
        Mock::given(method("GET"))
            .and(path("/card"))
            .and(query_param("ref", card_ref))
            .respond_with(ResponseTemplate::new(200).set_body_raw(html, "text/html; charset=ISO-8859-1"))
            .mount(&self.mtgpics)
            .await;
    }

    async fn image(server: &MockServer, at: &str, body: &[u8]) {
        Mock::given(method("GET"))
            .and(path(at))
            .respond_with(ResponseTemplate::new(200).set_body_raw(body.to_vec(), "image/jpeg"))
            .mount(server)
            .await;
    }
}

fn fixture(name: &str) -> Vec<u8> {
    std::fs::read(format!("{}/tests/fixtures/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap()
}

fn settings(out: &Path) -> Settings {
    Settings {
        output_dir: out.to_string_lossy().into_owned(),
        naming: "NAME [SET] {NUMBER}".into(),
        ..Settings::default()
    }
}

/// Runs to the end, returning the summary and every job's final status by id.
async fn run_to_end(http: &Http, input: RunInput, settings: &Settings) -> (RunSummary, Vec<(u32, JobStatus)>) {
    let events = Mutex::new(Vec::new());
    let emit = |event: RunEvent| events.lock().unwrap().push(event);
    let summary = run(
        http,
        input,
        settings,
        Local::default(),
        &CancellationToken::new(),
        None,
        &emit,
    )
    .await;
    let events = events.into_inner().unwrap();
    assert!(matches!(events.last(), Some(RunEvent::Finished { .. })));
    let mut finals: Vec<(u32, JobStatus)> = Vec::new();
    for event in events {
        if let RunEvent::Job { id, status } = event {
            finals.retain(|(seen, _)| *seen != id);
            finals.push((id, status));
        }
    }
    finals.sort_by_key(|(id, _)| *id);
    (summary, finals)
}

fn relative(file: &str, out: &Path) -> String {
    Path::new(file)
        .strip_prefix(out)
        .unwrap()
        .to_string_lossy()
        .replace('\\', "/")
}

#[tokio::test]
async fn downloads_a_list_with_mtgpics_first_and_scryfall_for_what_it_lacks() {
    let servers = Servers::start().await;
    let out = tempfile::tempdir().unwrap();

    // Two cards the list gives sets for are looked up in one batch; the third
    // isn't on Scryfall at all.
    Mock::given(method("POST"))
        .and(path("/cards/collection"))
        .and(body_partial_json(json!({ "identifiers": [
            { "set": "dom", "collector_number": "1" },
            { "set": "znr", "collector_number": "90" },
            { "name": "Nonexistent Card", "set": "dom" },
        ]})))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "data": [servers.card("Karn"), servers.card("Agadeem")],
            "not_found": [{ "name": "Nonexistent Card", "set": "dom" }],
        })))
        .expect(1)
        .mount(&servers.scryfall)
        .await;
    Mock::given(method("GET"))
        .and(path("/cards/named"))
        .respond_with(ResponseTemplate::new(404).set_body_json(json!({ "object": "error" })))
        .mount(&servers.scryfall)
        .await;

    servers.mtgpics_page("dom001", fixture("card_dom001.html")).await;
    servers.mtgpics_page("znr090", fixture("card_znr090.html")).await;
    Servers::image(&servers.mtgpics, "/pics/art/dom/001_1.jpg", JPEG).await;
    Servers::image(&servers.mtgpics, "/pics/art/znr/090.jpg", JPEG).await;
    // The back face's MTGPics image is gone, so it comes from Scryfall.
    Servers::image(
        &servers.cdn,
        "/art_crop/back/0/f/0f29a5f8-cd4c-4c6e-9a31-b8b1c1288a9e.jpg",
        JPEG,
    )
    .await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(JPEG.to_vec(), "image/jpeg"))
        .mount(&servers.cdn)
        .await;

    let text = "4 Karn, Scion of Urza (DOM) 1 *F*\nSideboard\nAgadeem's Awakening (ZNR) 90\n1 Nonexistent Card (dom)\n";
    let (summary, finals) = run_to_end(
        &servers.http(),
        RunInput::List {
            text: text.into(),
            folder: None,
        },
        &settings(out.path()),
    )
    .await;

    assert_eq!((summary.jobs, summary.done, summary.failed), (3, 2, 1));
    assert_eq!((summary.mtgpics_files, summary.scryfall_files), (2, 1));

    let JobStatus::Done { files, missing } = &finals[0].1 else {
        panic!("{:?}", finals[0])
    };
    assert!(missing.is_empty());
    assert_eq!(files[0].source, ArtSource::Mtgpics);
    assert_eq!(
        relative(&files[0].path, out.path()),
        "mtgpics/Karn, Scion of Urza [DOM] {1}.jpg"
    );

    let JobStatus::Done { files, .. } = &finals[1].1 else {
        panic!("{:?}", finals[1])
    };
    let saved: Vec<_> = files
        .iter()
        .map(|f| (f.source, relative(&f.path, out.path())))
        .collect();
    assert_eq!(
        saved,
        [
            (
                ArtSource::Mtgpics,
                "mtgpics/MDFC Front/Agadeem's Awakening [ZNR] {90}.jpg".to_owned()
            ),
            (
                ArtSource::Scryfall,
                "scryfall/MDFC Back/Agadeem, the Undercrypt [ZNR] {90}.jpg".to_owned()
            ),
        ]
    );
    for file in files {
        assert_eq!(std::fs::read(&file.path).unwrap(), JPEG);
    }

    assert_eq!(
        finals[2].1,
        JobStatus::Failed {
            error: "Not found on Scryfall".into()
        }
    );
    // Nothing half-downloaded is left behind.
    let leftovers = walk(out.path()).into_iter().filter(|p| p.ends_with(".part")).count();
    assert_eq!(leftovers, 0);
}

#[tokio::test]
async fn finds_cards_mtgpics_numbers_differently_through_one_checklist_read() {
    let servers = Servers::start().await;
    let out = tempfile::tempdir().unwrap();

    // Two cards whose collector numbers aren't MTGPics' refs for them.
    let mut karn = servers.card("Karn");
    karn["collector_number"] = json!("901");
    let mut will = karn.clone();
    will["name"] = json!("Adamant Will");
    will["collector_number"] = json!("902");
    will["artist"] = json!("Alex Konstad");
    Mock::given(method("GET"))
        .and(path("/cards/search"))
        .and(query_param("q", "set:dom"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "data": [karn, will], "has_more": false, "total_cards": 2,
        })))
        .mount(&servers.scryfall)
        .await;

    // dom901 and dom902 don't exist; dom001 is Karn's page, which links its set.
    servers.mtgpics_page("dom001", fixture("card_dom001.html")).await;
    servers
        .mtgpics_page(
            "dom002",
            b"<title>Adamant Will - mtgpics.com</title><img src=pics/art_th/dom/002.jpg>".to_vec(),
        )
        .await;
    Mock::given(method("GET"))
        .and(path("/card"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(b"No card found.".to_vec(), "text/html"))
        .mount(&servers.mtgpics)
        .await;
    Mock::given(method("GET"))
        .and(path("/set_checklist"))
        .and(query_param("set", "288"))
        .respond_with(
            ResponseTemplate::new(200).set_body_raw(fixture("checklist_288.html"), "text/html; charset=ISO-8859-1"),
        )
        .expect(1)
        .mount(&servers.mtgpics)
        .await;
    Servers::image(&servers.mtgpics, "/pics/art/dom/001_1.jpg", JPEG).await;
    Servers::image(&servers.mtgpics, "/pics/art/dom/002.jpg", PNG).await;

    let (summary, finals) = run_to_end(
        &servers.http(),
        RunInput::Search {
            query: "set:dom".into(),
        },
        &settings(out.path()),
    )
    .await;

    assert_eq!((summary.done, summary.mtgpics_files), (2, 2), "{finals:?}");
    let mut names: Vec<String> = finals
        .iter()
        .flat_map(|(_, status)| match status {
            JobStatus::Done { files, .. } => files.iter().map(|f| relative(&f.path, out.path())).collect::<Vec<_>>(),
            other => panic!("{other:?}"),
        })
        .collect();
    names.sort();
    // The PNG is saved as a PNG, whatever the URL said.
    assert_eq!(
        names,
        [
            "mtgpics/Adamant Will [DOM] {902}.png",
            "mtgpics/Karn, Scion of Urza [DOM] {901}.jpg"
        ]
    );
}

#[tokio::test]
async fn retries_a_rate_limited_request_and_follows_pages() {
    let servers = Servers::start().await;
    Mock::given(method("GET"))
        .and(path("/cards/search"))
        .respond_with(ResponseTemplate::new(429).insert_header("Retry-After", "0"))
        .up_to_n_times(1)
        .with_priority(1)
        .mount(&servers.scryfall)
        .await;
    let next = format!("{}/cards/search?page=2", servers.scryfall.uri());
    Mock::given(method("GET"))
        .and(path("/cards/search"))
        .and(query_param("q", "t:goblin"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "data": [servers.card("Karn")], "has_more": true, "next_page": next, "total_cards": 2,
        })))
        .mount(&servers.scryfall)
        .await;
    Mock::given(method("GET"))
        .and(path("/cards/search"))
        .and(query_param("page", "2"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "data": [servers.card("Swamp")], "has_more": false,
        })))
        .mount(&servers.scryfall)
        .await;

    let options = SearchOptions {
        unique: Unique::Art,
        include_extras: false,
        by_release: None,
    };
    let results = search(&servers.http(), "t:goblin", &options, 100).await.unwrap();
    let names: Vec<_> = results.cards.iter().map(|c| c.name.as_str()).collect();
    assert_eq!(names, ["Karn, Scion of Urza", "Swamp"]);
    assert_eq!(results.total, 2);
}

#[tokio::test]
async fn reports_a_bad_search_with_scryfalls_explanation() {
    let servers = Servers::start().await;
    Mock::given(method("GET"))
        .and(path("/cards/search"))
        .respond_with(ResponseTemplate::new(400).set_body_json(json!({
            "object": "error", "details": "All of your terms were ignored.",
        })))
        .mount(&servers.scryfall)
        .await;
    let out = tempfile::tempdir().unwrap();
    let events = Mutex::new(Vec::new());
    let emit = |event: RunEvent| events.lock().unwrap().push(event);
    let input = RunInput::Search { query: "zzz:".into() };
    run(
        &servers.http(),
        input,
        &settings(out.path()),
        Local::default(),
        &CancellationToken::new(),
        None,
        &emit,
    )
    .await;
    let events = events.into_inner().unwrap();
    assert!(
        matches!(&events[0], RunEvent::Error { message } if message.starts_with("All of your terms were ignored.")),
        "{events:?}"
    );
}

#[tokio::test]
async fn a_cancelled_run_cancels_its_jobs() {
    let servers = Servers::start().await;
    // Every lookup hangs, so the run is still working when it's cancelled.
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(200).set_delay(Duration::from_secs(30)))
        .mount(&servers.scryfall)
        .await;
    let out = tempfile::tempdir().unwrap();
    let cancel = CancellationToken::new();
    let events = Mutex::new(Vec::new());
    let emit = |event: RunEvent| events.lock().unwrap().push(event);
    let input = RunInput::List {
        text: "Damnation\nSwamp\nIsland".into(),
        folder: None,
    };
    let canceller = async {
        tokio::time::sleep(Duration::from_millis(200)).await;
        cancel.cancel();
    };
    let (http, settings) = (servers.http(), settings(out.path()));
    let (summary, ()) = tokio::join!(
        run(&http, input, &settings, Local::default(), &cancel, None, &emit),
        canceller
    );
    assert_eq!((summary.jobs, summary.cancelled), (3, 3));
}

#[tokio::test]
async fn saves_a_list_in_its_own_folder() {
    let servers = Servers::start().await;
    Mock::given(method("POST"))
        .and(path("/cards/collection"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "data": [servers.card("Karn")],
            "not_found": [],
        })))
        .mount(&servers.scryfall)
        .await;
    servers.mtgpics_page("dom001", fixture("card_dom001.html")).await;
    Servers::image(&servers.mtgpics, "/pics/art/dom/001_1.jpg", JPEG).await;

    let out = tempfile::tempdir().unwrap();
    let settings = Settings {
        list_folders: true,
        ..settings(out.path())
    };
    let events = Mutex::new(Vec::new());
    let emit = |event: RunEvent| events.lock().unwrap().push(event);
    let input = RunInput::List {
        text: "Karn, Scion of Urza (DOM) 1".into(),
        // Made safe as a folder name: no slashes, so no folders above it.
        folder: Some("../Karn: Superfriends".into()),
    };
    run(
        &servers.http(),
        input,
        &settings,
        Local::default(),
        &CancellationToken::new(),
        None,
        &emit,
    )
    .await;

    let folder = out.path().join("..Karn Superfriends");
    let events = events.into_inner().unwrap();
    assert!(
        matches!(&events[0], RunEvent::Planned { folder: planned, .. } if Path::new(planned) == folder),
        "{events:?}"
    );
    let saved: Vec<_> = walk(out.path()).iter().map(|file| relative(file, out.path())).collect();
    assert_eq!(saved, ["..Karn Superfriends/mtgpics/Karn, Scion of Urza [DOM] {1}.jpg"]);
}

#[tokio::test]
async fn a_list_folder_needs_the_setting_and_a_name() {
    let out = Path::new("out");
    let list = |folder: &str| RunInput::List {
        text: String::new(),
        folder: Some(folder.into()),
    };
    let on = Settings {
        list_folders: true,
        ..settings(out)
    };
    let planned_folder = |input: RunInput, settings: Settings| async move {
        let events = Mutex::new(Vec::new());
        let emit = |event: RunEvent| events.lock().unwrap().push(event);
        let http = Servers::start().await.http();
        run(
            &http,
            input,
            &settings,
            Local::default(),
            &CancellationToken::new(),
            None,
            &emit,
        )
        .await;
        match events.into_inner().unwrap().remove(0) {
            RunEvent::Planned { folder, .. } => PathBuf::from(folder),
            event => panic!("{event:?}"),
        }
    };
    assert_eq!(planned_folder(list("Deck"), on.clone()).await, out.join("Deck"));
    assert_eq!(planned_folder(list("Deck"), settings(out)).await, out);
    assert_eq!(planned_folder(list("   "), on).await, out);
}

#[tokio::test]
async fn saves_art_from_where_it_was_found_before() {
    let servers = Servers::start().await;
    Mock::given(method("POST"))
        .and(path("/cards/collection"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "data": [servers.card("Karn")],
            "not_found": [],
        })))
        .mount(&servers.scryfall)
        .await;
    // Karn's MTGPics page is read once, on the first run; its art is saved on both.
    Mock::given(method("GET"))
        .and(path("/card"))
        .and(query_param("ref", "dom001"))
        .respond_with(
            ResponseTemplate::new(200).set_body_raw(fixture("card_dom001.html"), "text/html; charset=ISO-8859-1"),
        )
        .expect(1)
        .mount(&servers.mtgpics)
        .await;
    Mock::given(method("GET"))
        .and(path("/pics/art/dom/001_1.jpg"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(JPEG.to_vec(), "image/jpeg"))
        .expect(2)
        .mount(&servers.mtgpics)
        .await;

    let dir = tempfile::tempdir().unwrap();
    let history = History::open(&dir.path().join("history.sqlite")).unwrap();
    let local = Local {
        cards: None,
        history: Some(&history),
        ..Local::default()
    };
    let out = tempfile::tempdir().unwrap();
    let list = || RunInput::List {
        text: "Karn, Scion of Urza (DOM) 1".into(),
        folder: None,
    };
    for _ in 0..2 {
        let summary = run(
            &servers.http(),
            list(),
            &settings(out.path()),
            local,
            &CancellationToken::new(),
            None,
            &|_| {},
        )
        .await;
        assert_eq!((summary.done, summary.mtgpics_files), (1, 1));
    }

    let karn: mtg_art_core::card::Card = serde_json::from_value(servers.card("Karn")).unwrap();
    let remembered = history.remembered(&karn, 1).unwrap().unwrap();
    assert_eq!(
        remembered.mtgpics,
        [Some(format!("{}/pics/art/dom/001_1.jpg", servers.mtgpics.uri()))]
    );
}

#[tokio::test]
async fn finds_art_again_when_it_has_moved() {
    let servers = Servers::start().await;
    let karn_json = servers.card("Karn");
    Mock::given(method("POST"))
        .and(path("/cards/collection"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "data": [karn_json],
            "not_found": [],
        })))
        .mount(&servers.scryfall)
        .await;
    servers.mtgpics_page("dom001", fixture("card_dom001.html")).await;
    Servers::image(&servers.mtgpics, "/pics/art/dom/001_1.jpg", JPEG).await;

    // The log has Karn's art somewhere MTGPics no longer has it.
    let dir = tempfile::tempdir().unwrap();
    let history = History::open(&dir.path().join("history.sqlite")).unwrap();
    let karn: mtg_art_core::card::Card = serde_json::from_value(karn_json).unwrap();
    let moved = format!("{}/pics/art/dom/old.jpg", servers.mtgpics.uri());
    history
        .remember(&karn, &[Some(moved)], std::time::SystemTime::now())
        .unwrap();

    let out = tempfile::tempdir().unwrap();
    let local = Local {
        cards: None,
        history: Some(&history),
        ..Local::default()
    };
    let input = RunInput::List {
        text: "Karn, Scion of Urza (DOM) 1".into(),
        folder: None,
    };
    let summary = run(
        &servers.http(),
        input,
        &settings(out.path()),
        local,
        &CancellationToken::new(),
        None,
        &|_| {},
    )
    .await;
    assert_eq!((summary.done, summary.mtgpics_files), (1, 1));
    assert_eq!(
        history.remembered(&karn, 1).unwrap().unwrap().mtgpics,
        [Some(format!("{}/pics/art/dom/001_1.jpg", servers.mtgpics.uri()))]
    );
}

/// Real cards from Scryfall, gzipped as its bulk data files are, with their
/// image links pointed at `cdn`.
fn bulk_file(cdn: &str) -> Vec<u8> {
    let jsonl = String::from_utf8(fixture("default_cards.jsonl"))
        .unwrap()
        .replace("https://cards.scryfall.io", cdn);
    let mut gz = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    std::io::Write::write_all(&mut gz, jsonl.as_bytes()).unwrap();
    gz.finish().unwrap()
}

/// Mounts Scryfall's bulk data list and file, as published at `updated_at`.
async fn publish_bulk_data(servers: &Servers, updated_at: &str) {
    Mock::given(method("GET"))
        .and(path("/bulk-data/default_cards"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "object": "bulk_data",
            "type": "default_cards",
            "updated_at": updated_at,
            "jsonl_download_uri": format!("{}/file/default-cards.jsonl.gz", servers.scryfall.uri()),
        })))
        .mount(&servers.scryfall)
        .await;
    Mock::given(method("GET"))
        .and(path("/file/default-cards.jsonl.gz"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(bulk_file(&servers.cdn.uri()), "application/gzip"))
        .expect(1)
        .mount(&servers.scryfall)
        .await;
}

#[tokio::test]
async fn downloads_card_data_once_per_published_file() {
    let servers = Servers::start().await;
    publish_bulk_data(&servers, "2026-11-07T10:06:55.230+00:00").await;
    let dir = tempfile::tempdir().unwrap();
    let http = servers.http();

    let data = CardData::open(dir.path().to_owned());
    assert!(data.current().is_none());
    assert!(data.refresh(&http).await.unwrap());
    assert_eq!(data.status().cards, 31);
    // The same file again isn't downloaded again — by this process or the next.
    assert!(!data.refresh(&http).await.unwrap());
    let next = CardData::open(dir.path().to_owned());
    assert!(!next.refresh(&http).await.unwrap());
    assert_eq!(next.current().unwrap().updated_at(), "2026-11-07T10:06:55.230+00:00");
}

#[tokio::test]
async fn looks_a_list_up_in_the_card_data_without_asking_scryfall() {
    let servers = Servers::start().await;
    publish_bulk_data(&servers, "2026-11-07T10:06:55.230+00:00").await;
    let dir = tempfile::tempdir().unwrap();
    let http = servers.http();
    let data = CardData::open(dir.path().to_owned());
    data.refresh(&http).await.unwrap();

    // Scryfall's lookups aren't asked: every card is in the data.
    for at in ["/cards/collection", "/cards/search", "/cards/named"] {
        Mock::given(path(at))
            .respond_with(ResponseTemplate::new(500))
            .expect(0)
            .mount(&servers.scryfall)
            .await;
    }
    servers.mtgpics_page("dom001", fixture("card_dom001.html")).await;
    Servers::image(&servers.mtgpics, "/pics/art/dom/001_1.jpg", JPEG).await;
    // Nothing else is on MTGPics, so the rest comes from Scryfall's images.
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(JPEG.to_vec(), "image/jpeg"))
        .mount(&servers.cdn)
        .await;

    let out = tempfile::tempdir().unwrap();
    let settings = Settings {
        layout_folders: false,
        ..settings(out.path())
    };
    let text =
        "Karn, Scion of Urza (DOM) 1\nBlightsteel Colossus\n1 Agadeem's Awakening [znr] {90}\nLightning Bolt (lea)";
    let cards = data.current().unwrap();
    let events = Mutex::new(Vec::new());
    let emit = |event: RunEvent| events.lock().unwrap().push(event);
    let input = RunInput::List {
        text: text.into(),
        folder: None,
    };
    let summary = run(
        &http,
        input,
        &settings,
        Local {
            cards: Some(&cards),
            history: None,
            ..Local::default()
        },
        &CancellationToken::new(),
        None,
        &emit,
    )
    .await;
    assert_eq!(
        (summary.jobs, summary.done, summary.failed),
        (4, 4, 0),
        "{:?}",
        events.lock().unwrap()
    );

    let mut saved: Vec<_> = walk(out.path()).iter().map(|file| relative(file, out.path())).collect();
    saved.sort();
    assert_eq!(
        saved,
        [
            "mtgpics/Karn, Scion of Urza [DOM] {1}.jpg",
            "scryfall/Agadeem's Awakening [ZNR] {90}.jpg",
            "scryfall/Agadeem, the Undercrypt [ZNR] {90}.jpg",
            // The newest printing of a name.
            "scryfall/Blightsteel Colossus [SLD] {2223}.jpg",
            "scryfall/Lightning Bolt [LEA] {161}.jpg",
        ]
    );

    // Each job says how many images it will save: a card found in the data
    // as soon as the jobs are announced, and a name alone once it's looked up.
    let events = events.into_inner().unwrap();
    let Some(RunEvent::Planned { jobs, .. }) = events.iter().find(|event| matches!(event, RunEvent::Planned { .. }))
    else {
        panic!("no planned event: {events:?}")
    };
    let planned: Vec<_> = jobs.iter().map(|job| job.images).collect();
    assert_eq!(planned, [Some(1), None, Some(2), Some(1)]);
    let mut downloading: Vec<_> = events
        .iter()
        .filter_map(|event| match event {
            RunEvent::Job {
                id,
                status: JobStatus::Downloading { images },
            } => Some((*id, *images)),
            _ => None,
        })
        .collect();
    downloading.sort_unstable();
    assert_eq!(downloading, [(1, 1), (2, 1), (3, 2), (4, 1)]);
}

fn walk(dir: &Path) -> Vec<String> {
    let mut found = Vec::new();
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            found.extend(walk(&path));
        } else {
            found.push(path.to_string_lossy().into_owned());
        }
    }
    // `read_dir`'s order is the file system's: alphabetical on NTFS, but not on
    // ext4, so CI on Linux would see the same files in another order.
    found.sort();
    found
}

// --- Art the user found themselves ------------------------------------------

/// A made-up painting: overlapping ellipses of random sizes and colours, as
/// `verify`'s own tests draw them. Tests never use real art.
fn painting(width: u32, height: u32, seed: u32) -> image::DynamicImage {
    let mut state = u64::from(seed).wrapping_mul(6_364_136_223_846_793_005).wrapping_add(1);
    let mut random = move || {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        (state >> 33) as f32 / (1u64 << 31) as f32
    };
    let mut image = image::RgbImage::from_pixel(width, height, image::Rgb([70, 80, 90]));
    for _ in 0..60 {
        let (cx, cy) = (random() * width as f32, random() * height as f32);
        let (rx, ry) = (
            (0.02 + random() * 0.15) * width as f32,
            (0.02 + random() * 0.15) * height as f32,
        );
        let colour = image::Rgb([random(), random(), random()].map(|c| (c * 255.0) as u8));
        let span = |c: f32, r: f32, max: u32| ((c - r).max(0.0) as u32)..((c + r).ceil() as u32).min(max);
        for y in span(cy, ry, height) {
            for x in span(cx, rx, width) {
                let (dx, dy) = ((x as f32 - cx) / rx, (y as f32 - cy) / ry);
                if dx * dx + dy * dy <= 1.0 {
                    image.put_pixel(x, y, colour);
                }
            }
        }
    }
    image::DynamicImage::ImageRgb8(image)
}

fn jpeg(image: &image::DynamicImage) -> Vec<u8> {
    let mut bytes = Vec::new();
    image
        .to_rgb8()
        .write_to(&mut std::io::Cursor::new(&mut bytes), image::ImageFormat::Jpeg)
        .unwrap();
    bytes
}

/// Karn's art, uncropped, with Scryfall's art crop of it on the mock CDN;
/// and Karn on the mock Scryfall.
async fn karn_with_art(servers: &Servers) -> image::DynamicImage {
    let art = painting(1200, 900, 1);
    let crop =
        art.crop_imm(120, 100, 960, 960 * 457 / 626)
            .resize_exact(626, 457, image::imageops::FilterType::Triangle);
    Servers::image(
        &servers.cdn,
        "/art_crop/front/0/7/07a3d9e8-8597-498b-869c-cff79e0df516.jpg",
        &jpeg(&crop),
    )
    .await;
    Mock::given(method("POST"))
        .and(path("/cards/collection"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "data": [servers.card("Karn")],
            "not_found": [],
        })))
        .mount(&servers.scryfall)
        .await;
    art
}

const KARN_ART: &str = "792b699f-87ea-4608-aac5-e6d5e96feacb";

#[tokio::test]
async fn saves_a_larger_copy_the_user_found_in_place_of_scryfalls() {
    let servers = Servers::start().await;
    let art = karn_with_art(&servers).await;
    let http = servers.http();
    let out = tempfile::tempdir().unwrap();
    let settings = settings(out.path());
    let dir = tempfile::tempdir().unwrap();
    let history = History::open(&dir.path().join("history.sqlite")).unwrap();

    // What the run saved, and what the user saved in the Lens window.
    let scryfall_file = out.path().join("scryfall/Karn, Scion of Urza [DOM] {1}.jpg");
    std::fs::create_dir_all(scryfall_file.parent().unwrap()).unwrap();
    std::fs::write(&scryfall_file, JPEG).unwrap();
    let downloaded = dir.path().join("lens-0.part");
    std::fs::write(&downloaded, jpeg(&art)).unwrap();

    let target = manual::prepare(&http, None, &settings, "DOM", "1", 0, None)
        .await
        .unwrap();
    assert_eq!(target.face.name, "Karn, Scion of Urza");
    let found = manual::Found {
        image_url: "https://cdna.artstation.com/p/assets/images/karn/4k/karn.jpg",
        page: Some("https://www.artstation.com/artwork/karn"),
        site: Some(manual::Site::Artstation),
    };
    let destination = manual::Destination {
        settings: &settings,
        list_folder: None,
        replace: Some(&scryfall_file),
    };
    let imported = manual::import(
        &http,
        Some(&history),
        &target,
        destination,
        &downloaded,
        found,
        manual::Check::First,
    )
    .await
    .unwrap();

    let manual::Imported::Saved { file, replaced } = imported else {
        panic!("not saved: {imported:?}");
    };
    assert_eq!(
        relative(&file.path, out.path()),
        "web/Karn, Scion of Urza [DOM] {1}.jpg"
    );
    assert_eq!(file.source, ArtSource::Web);
    assert_eq!(file.page.as_deref(), found.page);
    // Where the image itself is, the artwork it's a copy of, and where the user looked.
    assert_eq!(file.url.as_deref(), Some(found.image_url));
    assert_eq!(file.illustration.as_deref(), Some(KARN_ART));
    assert_eq!(file.site, Some(manual::Site::Artstation));
    assert_eq!(file.size.map(|s| (s.width, s.height)), Some((1200, 900)));
    assert_eq!(replaced.as_deref(), Some(scryfall_file.to_string_lossy().as_ref()));
    assert!(!scryfall_file.exists(), "Scryfall's file is replaced");
    assert!(downloaded.exists(), "the download is left for the caller");
    assert_eq!(
        history.found_by_hand(KARN_ART).unwrap().map(|f| f.url),
        Some(found.image_url.to_owned())
    );
}

#[tokio::test]
async fn asks_before_saving_an_image_that_is_not_the_art() {
    let servers = Servers::start().await;
    karn_with_art(&servers).await;
    let http = servers.http();
    let out = tempfile::tempdir().unwrap();
    let settings = settings(out.path());
    let dir = tempfile::tempdir().unwrap();
    let downloaded = dir.path().join("lens-0.part");
    std::fs::write(&downloaded, jpeg(&painting(1200, 900, 2))).unwrap();
    let target = manual::prepare(&http, None, &settings, "dom", "1", 0, None)
        .await
        .unwrap();
    let found = manual::Found {
        image_url: "https://example.com/other.jpg",
        page: None,
        site: None,
    };
    let destination = manual::Destination {
        settings: &settings,
        list_folder: None,
        replace: None,
    };

    let imported = manual::import(
        &http,
        None,
        &target,
        destination,
        &downloaded,
        found,
        manual::Check::First,
    )
    .await;
    assert_eq!(imported.unwrap(), manual::Imported::Doubtful(manual::Doubt::Different));
    assert!(!out.path().join("web").exists(), "nothing is saved");

    // The user says to save it anyway.
    let anyway = manual::Check::Seen(Some(manual::Doubt::Different));
    let imported = manual::import(&http, None, &target, destination, &downloaded, found, anyway).await;
    let manual::Imported::Saved { file, replaced: None } = imported.unwrap() else {
        panic!("it wasn't saved");
    };
    assert!(!file.whole_card, "it isn't a card scan");
    assert_eq!(walk(out.path()).len(), 1);

    // Not an image at all.
    std::fs::write(&downloaded, b"<html>").unwrap();
    let imported = manual::import(&http, None, &target, destination, &downloaded, found, anyway).await;
    assert!(imported.is_err());
}

#[tokio::test]
async fn later_runs_save_the_users_copy_from_where_they_found_it() {
    let servers = Servers::start().await;
    let art = karn_with_art(&servers).await;
    // Asked for as the page it was on asks for it: some sites refuse a
    // request for an image that doesn't come from one of their pages.
    Mock::given(method("GET"))
        .and(path("/found/karn.jpg"))
        .and(header("referer", "https://example.com/karn"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(jpeg(&art), "image/jpeg"))
        .mount(&servers.cdn)
        .await;
    // MTGPics isn't asked about a face the user found art for.
    Mock::given(method("GET"))
        .and(path("/card"))
        .respond_with(ResponseTemplate::new(404))
        .expect(0)
        .mount(&servers.mtgpics)
        .await;
    let dir = tempfile::tempdir().unwrap();
    let history = History::open(&dir.path().join("history.sqlite")).unwrap();
    let found = FoundByHand {
        url: format!("{}/found/karn.jpg", servers.cdn.uri()),
        page: Some("https://example.com/karn".into()),
    };
    history.remember_found_by_hand(KARN_ART, &found).unwrap();
    // Found through Google Lens.
    let copy = mtg_art_core::history::FoundCopy {
        url: found.url.clone(),
        page: found.page.clone(),
        site: Some(manual::Site::Lens.key().into()),
        size: None,
        whole_card: false,
    };
    history.remember_found_copy(KARN_ART, &copy).unwrap();

    let out = tempfile::tempdir().unwrap();
    let events = Mutex::new(Vec::new());
    let summary = run(
        &servers.http(),
        RunInput::List {
            text: "Karn, Scion of Urza (DOM) 1".into(),
            folder: None,
        },
        &settings(out.path()),
        Local {
            cards: None,
            history: Some(&history),
            ..Local::default()
        },
        &CancellationToken::new(),
        None,
        &|event| events.lock().unwrap().push(event),
    )
    .await;
    assert_eq!((summary.done, summary.web_files), (1, 1));
    let files: Vec<_> = events
        .into_inner()
        .unwrap()
        .into_iter()
        .filter_map(|event| match event {
            RunEvent::Job {
                status: JobStatus::Done { files, .. },
                ..
            } => Some(files),
            _ => None,
        })
        .flatten()
        .collect();
    assert_eq!(files.len(), 1);
    assert_eq!(
        relative(&files[0].path, out.path()),
        "web/Karn, Scion of Urza [DOM] {1}.jpg"
    );
    assert_eq!(files[0].page, found.page);
    assert_eq!(files[0].site, Some(manual::Site::Lens));
}

#[tokio::test]
async fn forgets_the_users_copy_once_it_is_gone() {
    let servers = Servers::start().await;
    karn_with_art(&servers).await;
    servers.mtgpics_page("dom001", fixture("card_dom001.html")).await;
    Servers::image(&servers.mtgpics, "/pics/art/dom/001_1.jpg", JPEG).await;
    let dir = tempfile::tempdir().unwrap();
    let history = History::open(&dir.path().join("history.sqlite")).unwrap();
    let gone = FoundByHand {
        url: format!("{}/gone.jpg", servers.cdn.uri()),
        page: None,
    };
    history.remember_found_by_hand(KARN_ART, &gone).unwrap();

    let out = tempfile::tempdir().unwrap();
    let summary = run(
        &servers.http(),
        RunInput::List {
            text: "Karn, Scion of Urza (DOM) 1".into(),
            folder: None,
        },
        &settings(out.path()),
        Local {
            cards: None,
            history: Some(&history),
            ..Local::default()
        },
        &CancellationToken::new(),
        None,
        &|_| {},
    )
    .await;
    assert_eq!((summary.done, summary.web_files, summary.mtgpics_files), (1, 0, 1));
    assert_eq!(history.found_by_hand(KARN_ART).unwrap(), None);
}

/// Runs Karn once with `history`, returning the summary.
async fn run_karn(servers: &Servers, history: &History, out: &Path) -> RunSummary {
    run(
        &servers.http(),
        RunInput::List {
            text: "Karn, Scion of Urza (DOM) 1".into(),
            folder: None,
        },
        &settings(out),
        Local {
            cards: None,
            history: Some(history),
            ..Local::default()
        },
        &CancellationToken::new(),
        None,
        &|_| {},
    )
    .await
}

#[tokio::test]
async fn checks_the_users_copy_again_before_saving_it() {
    let servers = Servers::start().await;
    karn_with_art(&servers).await;
    servers.mtgpics_page("dom001", fixture("card_dom001.html")).await;
    Servers::image(&servers.mtgpics, "/pics/art/dom/001_1.jpg", JPEG).await;
    // Something else is at the copy's address now.
    Servers::image(&servers.cdn, "/found/karn.jpg", &jpeg(&painting(1400, 1050, 9))).await;
    let dir = tempfile::tempdir().unwrap();
    let history = History::open(&dir.path().join("history.sqlite")).unwrap();
    let url = format!("{}/found/karn.jpg", servers.cdn.uri());
    let found = FoundByHand {
        url: url.clone(),
        page: None,
    };
    history.remember_found_by_hand(KARN_ART, &found).unwrap();

    let out = tempfile::tempdir().unwrap();
    let summary = run_karn(&servers, &history, out.path()).await;
    assert_eq!((summary.done, summary.web_files, summary.mtgpics_files), (1, 0, 1));
    assert_eq!(history.found_by_hand(KARN_ART).unwrap(), None, "it's forgotten");

    // But an image the user saved though the check doubted it is theirs to
    // keep, while it's the size it was when they saved it.
    history.remember_found_by_hand(KARN_ART, &found).unwrap();
    let copy = |width, height| mtg_art_core::history::FoundCopy {
        url: url.clone(),
        page: None,
        site: None,
        size: Some(mtg_art_core::imagesize::ImageSize { width, height }),
        whole_card: false,
    };
    history.remember_found_copy(KARN_ART, &copy(1400, 1050)).unwrap();
    let out = tempfile::tempdir().unwrap();
    let summary = run_karn(&servers, &history, out.path()).await;
    assert_eq!((summary.done, summary.web_files), (1, 1));
    assert!(history.found_by_hand(KARN_ART).unwrap().is_some());
}

#[tokio::test]
async fn keeps_a_card_scan_a_card_scan_when_it_cant_be_checked_again() {
    let servers = Servers::start().await;
    // Karn, but Scryfall's art crop won't download: the copy can't be checked.
    Mock::given(method("POST"))
        .and(path("/cards/collection"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "data": [servers.card("Karn")],
            "not_found": [],
        })))
        .mount(&servers.scryfall)
        .await;
    Servers::image(&servers.cdn, "/found/scan.jpg", &jpeg(&painting(745, 1040, 4))).await;
    let dir = tempfile::tempdir().unwrap();
    let history = History::open(&dir.path().join("history.sqlite")).unwrap();
    let url = format!("{}/found/scan.jpg", servers.cdn.uri());
    let found = FoundByHand {
        url: url.clone(),
        page: None,
    };
    history.remember_found_by_hand(KARN_ART, &found).unwrap();
    let scan = mtg_art_core::history::FoundCopy {
        url,
        page: None,
        site: Some(manual::Site::Instagram.key().into()),
        size: Some(mtg_art_core::imagesize::ImageSize {
            width: 745,
            height: 1040,
        }),
        whole_card: true,
    };
    history.remember_found_copy(KARN_ART, &scan).unwrap();

    let out = tempfile::tempdir().unwrap();
    let events = Mutex::new(Vec::new());
    let summary = run(
        &servers.http(),
        RunInput::List {
            text: "Karn, Scion of Urza (DOM) 1".into(),
            folder: None,
        },
        &settings(out.path()),
        Local {
            cards: None,
            history: Some(&history),
            ..Local::default()
        },
        &CancellationToken::new(),
        None,
        &|event| events.lock().unwrap().push(event),
    )
    .await;
    assert_eq!((summary.done, summary.web_files), (1, 1));
    let files: Vec<_> = events
        .into_inner()
        .unwrap()
        .into_iter()
        .filter_map(|event| match event {
            RunEvent::Job {
                status: JobStatus::Done { files, .. },
                ..
            } => Some(files),
            _ => None,
        })
        .flatten()
        .collect();
    assert_eq!(files.len(), 1);
    assert!(files[0].whole_card, "still the card scan the user saved");
}

#[tokio::test]
async fn keeps_only_a_copy_that_can_be_downloaded_again() {
    let servers = Servers::start().await;
    let art = karn_with_art(&servers).await;
    let http = servers.http();
    let out = tempfile::tempdir().unwrap();
    let settings = settings(out.path());
    let dir = tempfile::tempdir().unwrap();
    let history = History::open(&dir.path().join("history.sqlite")).unwrap();
    let downloaded = dir.path().join("blob.part");
    std::fs::write(&downloaded, jpeg(&art)).unwrap();
    let target = manual::prepare(&http, None, &settings, "dom", "1", 0, None)
        .await
        .unwrap();
    let found = manual::Found {
        image_url: "blob:https://www.instagram.com/3f1c",
        page: Some("https://www.instagram.com/p/karn/"),
        site: Some(manual::Site::Instagram),
    };
    let destination = manual::Destination {
        settings: &settings,
        list_folder: None,
        replace: None,
    };
    let imported = manual::import(
        &http,
        Some(&history),
        &target,
        destination,
        &downloaded,
        found,
        manual::Check::First,
    )
    .await
    .unwrap();
    let manual::Imported::Saved { file, .. } = imported else {
        panic!("not saved this once: {imported:?}");
    };
    // A page's own address for an image is no address to send on.
    assert_eq!(file.url, None);
    assert_eq!(file.illustration.as_deref(), Some(KARN_ART));
    assert_eq!(file.site, Some(manual::Site::Instagram));
    assert_eq!(history.found_by_hand(KARN_ART).unwrap(), None);
    assert!(history.found_copies(KARN_ART).unwrap().is_empty());
}

/// A card by `artist`, to look for a larger copy of.
fn target_by(artist: &str) -> manual::Target {
    let card: mtg_art_core::card::Card = serde_json::from_value(json!({
        "name": "Twilight Prophet", "set": "rix", "collector_number": "88", "artist": artist,
        "image_uris": { "art_crop": "https://cards.scryfall.io/art_crop/front/x.jpg" }
    }))
    .unwrap();
    let face = mtg_art_core::faces::plan_faces(&card, &Settings::default()).remove(0);
    manual::Target { card, face }
}

#[tokio::test]
async fn opens_the_website_mtgpics_links_for_the_artist() {
    let servers = Servers::start().await;
    // The list of artists is read once, and each artist's page once: after
    // that, the history answers.
    Mock::given(method("GET"))
        .and(path("/illustrators"))
        .respond_with(
            ResponseTemplate::new(200).set_body_raw(fixture("illustrators.html"), "text/html; charset=ISO-8859-1"),
        )
        .expect(1)
        .mount(&servers.mtgpics)
        .await;
    for id in ["729", "841"] {
        Mock::given(method("GET"))
            .and(path("/illus"))
            .and(query_param("art", id))
            .respond_with(
                ResponseTemplate::new(200)
                    .set_body_raw(fixture(&format!("illus_{id}.html")), "text/html; charset=ISO-8859-1"),
            )
            .expect(1)
            .mount(&servers.mtgpics)
            .await;
    }
    let http = servers.http();
    let artists = mtg_art_core::mtgpics::Artists::default();
    let dir = tempfile::tempdir().unwrap();
    let history = History::open(&dir.path().join("history.sqlite")).unwrap();
    let website = manual::Site::Website;

    for _ in 0..2 {
        let url = manual::site_url(&http, Some(&history), &artists, &target_by("Seb McKinnon"), website)
            .await
            .unwrap();
        assert_eq!(url.as_str(), "http://www.sebmckinnon.com/");
    }
    for _ in 0..2 {
        let error = manual::site_url(&http, Some(&history), &artists, &target_by("Dmitry Burmak"), website)
            .await
            .unwrap_err();
        assert_eq!(error.to_string(), "MTGPics doesn't list a website for Dmitry Burmak.");
    }
    // The other sites are searches, with nothing to look up.
    let url = manual::site_url(
        &http,
        None,
        &artists,
        &target_by("Dmitry Burmak"),
        manual::Site::Artstation,
    )
    .await
    .unwrap();
    assert_eq!(
        url.as_str(),
        "https://www.artstation.com/search/artists?query=Dmitry+Burmak"
    );
}

#[tokio::test]
async fn asks_for_mtgpics_list_of_artists_again_when_it_had_no_one_on_it() {
    let servers = Servers::start().await;
    // A page with no artists on it the first time, the list the next.
    Mock::given(method("GET"))
        .and(path("/illustrators"))
        .respond_with(ResponseTemplate::new(200).set_body_string("<html>Down for maintenance</html>"))
        .up_to_n_times(1)
        .mount(&servers.mtgpics)
        .await;
    Mock::given(method("GET"))
        .and(path("/illustrators"))
        .respond_with(
            ResponseTemplate::new(200).set_body_raw(fixture("illustrators.html"), "text/html; charset=ISO-8859-1"),
        )
        .mount(&servers.mtgpics)
        .await;
    Mock::given(method("GET"))
        .and(path("/illus"))
        .and(query_param("art", "729"))
        .respond_with(
            ResponseTemplate::new(200).set_body_raw(fixture("illus_729.html"), "text/html; charset=ISO-8859-1"),
        )
        .mount(&servers.mtgpics)
        .await;
    let http = servers.http();
    let artists = mtg_art_core::mtgpics::Artists::default();
    let dir = tempfile::tempdir().unwrap();
    let history = History::open(&dir.path().join("history.sqlite")).unwrap();
    let target = target_by("Seb McKinnon");
    let website = manual::Site::Website;

    assert!(manual::site_url(&http, Some(&history), &artists, &target, website)
        .await
        .is_err());
    // Nothing was noted of the artist, so the next try asks MTGPics.
    assert_eq!(history.artist_website("Seb McKinnon").unwrap(), None);
    let url = manual::site_url(&http, Some(&history), &artists, &target, website)
        .await
        .unwrap();
    assert_eq!(url.as_str(), "http://www.sebmckinnon.com/");
}

#[tokio::test]
async fn offers_the_images_of_a_page_art_first() {
    let servers = Servers::start().await;
    let art = karn_with_art(&servers).await;
    // The page's images: an avatar, another painting, a card scan of the art,
    // and the art itself.
    let crop =
        art.crop_imm(120, 100, 960, 960 * 457 / 626)
            .resize_exact(626, 457, image::imageops::FilterType::Triangle);
    let mut card = image::RgbImage::from_pixel(745, 1040, image::Rgb([30, 30, 30]));
    image::imageops::overlay(&mut card, &crop.to_rgb8(), 60, 110);
    Servers::image(&servers.cdn, "/avatar.jpg", &jpeg(&painting(150, 150, 3))).await;
    Servers::image(&servers.cdn, "/other.jpg", &jpeg(&painting(900, 675, 4))).await;
    Servers::image(&servers.cdn, "/scan.jpg", &jpeg(&image::DynamicImage::ImageRgb8(card))).await;
    Servers::image(&servers.cdn, "/art.jpg", &jpeg(&art)).await;
    let image = |name: &str, width, height| manual::PageImage {
        url: format!("{}/{name}", servers.cdn.uri()),
        width,
        height,
    };

    let http = servers.http();
    let out = tempfile::tempdir().unwrap();
    let settings = settings(out.path());
    let dir = tempfile::tempdir().unwrap();
    let target = manual::prepare(&http, None, &settings, "dom", "1", 0, None)
        .await
        .unwrap();
    let images = vec![
        image("avatar.jpg", 150, 150),
        image("scan.jpg", 745, 1040),
        image("other.jpg", 900, 675),
        image("missing.jpg", 2000, 1500),
        image("art.jpg", 1200, 900),
    ];
    let found = manual::fetch_page_images(&http, Some(&target), &images, None, dir.path())
        .await
        .unwrap();

    // The avatar is too small to try and the missing image is left out; the
    // art comes first, then the card scan, then the other painting.
    let seen: Vec<_> = found
        .iter()
        .map(|c| (c.image_url.rsplit('/').next().unwrap(), c.size.width, c.doubt))
        .collect();
    assert_eq!(
        seen,
        [
            ("art.jpg", 1200, None),
            ("scan.jpg", 745, Some(manual::Doubt::CardScan)),
            ("other.jpg", 900, Some(manual::Doubt::Different)),
        ]
    );
    assert!(found.iter().all(|c| c.downloaded.exists()));
    assert_eq!(found[0].downloaded.extension().unwrap(), "jpg");

    // The one the user chooses is saved as the art.
    let destination = manual::Destination {
        settings: &settings,
        list_folder: None,
        replace: None,
    };
    let page = Some("https://www.instagram.com/p/karn/");
    let from = manual::Found {
        image_url: &found[0].image_url,
        page,
        site: Some(manual::Site::Instagram),
    };
    let seen = manual::Check::Seen(found[0].doubt);
    let imported = manual::import(&http, None, &target, destination, &found[0].downloaded, from, seen)
        .await
        .unwrap();
    let manual::Imported::Saved { file, .. } = imported else {
        panic!("the art wasn't saved");
    };
    assert_eq!(
        relative(&file.path, out.path()),
        "web/Karn, Scion of Urza [DOM] {1}.jpg"
    );
    assert_eq!(file.page.as_deref(), page);
    assert_eq!(file.size.map(|s| s.width), Some(1200));
    assert!(!file.whole_card);

    // The card scan, chosen though the check said what it is, is marked as one.
    let from = manual::Found {
        image_url: &found[1].image_url,
        page,
        site: Some(manual::Site::Instagram),
    };
    let seen = manual::Check::Seen(found[1].doubt);
    let imported = manual::import(&http, None, &target, destination, &found[1].downloaded, from, seen)
        .await
        .unwrap();
    let manual::Imported::Saved { file, .. } = imported else {
        panic!("the card scan wasn't saved");
    };
    assert!(file.whole_card);

    // A page with nothing large enough has nothing to choose from.
    let none = manual::fetch_page_images(&http, Some(&target), &[image("avatar.jpg", 150, 150)], None, dir.path())
        .await
        .unwrap();
    assert!(none.is_empty());
}

/// A themed deck's art isn't the card's, so there's nothing to check it against.
#[tokio::test]
async fn offers_a_pages_images_largest_first_with_no_art_to_check_against() {
    let servers = Servers::start().await;
    for (name, width, height) in [("small.jpg", 700, 500), ("large.jpg", 900, 700)] {
        Servers::image(&servers.cdn, &format!("/{name}"), &jpeg(&painting(width, height, 1))).await;
    }
    let images = ["small.jpg", "large.jpg", "gone.jpg"].map(|name| manual::PageImage {
        url: format!("{}/{name}", servers.cdn.uri()),
        width: 0,
        height: 0,
    });
    let dir = tempfile::tempdir().unwrap();
    let found = manual::fetch_page_images(&servers.http(), None, &images, None, dir.path())
        .await
        .unwrap();
    let seen: Vec<_> = found
        .iter()
        .map(|image| {
            (
                image.image_url.rsplit('/').next().unwrap(),
                image.size.width,
                image.doubt,
            )
        })
        .collect();
    assert_eq!(seen, [("large.jpg", 900, None), ("small.jpg", 700, None)]);
}

#[tokio::test]
async fn goes_back_to_mtgpics_art_and_to_a_copy_the_user_found() {
    let servers = Servers::start().await;
    let art = karn_with_art(&servers).await;
    Servers::image(
        &servers.mtgpics,
        "/pics/art/dom/001_1.jpg",
        &jpeg(&painting(1600, 1200, 5)),
    )
    .await;
    Servers::image(&servers.cdn, "/found/karn.jpg", &jpeg(&art)).await;
    let http = servers.http();
    let out = tempfile::tempdir().unwrap();
    let settings = settings(out.path());
    let dir = tempfile::tempdir().unwrap();
    let history = History::open(&dir.path().join("history.sqlite")).unwrap();
    let target = manual::prepare(&http, None, &settings, "DOM", "1", 0, None)
        .await
        .unwrap();
    let scryfall = target.face.scryfall_url.clone().unwrap();
    // Scryfall's image is the art crop karn_with_art serves.

    // MTGPics had Karn's art, and the user found two larger copies, the
    // ArtStation one saved last.
    let mtgpics = format!("{}/pics/art/dom/001_1.jpg", servers.mtgpics.uri());
    history
        .remember(&target.card, &[Some(mtgpics.clone())], std::time::SystemTime::now())
        .unwrap();
    let artstation = format!("{}/found/karn.jpg", servers.cdn.uri());
    let copies = [
        ("https://cdn.example/lens.jpg", None, manual::Site::Lens, 1000),
        (
            artstation.as_str(),
            Some("https://www.artstation.com/artwork/karn"),
            manual::Site::Artstation,
            1200,
        ),
    ];
    for (url, page, site, width) in copies {
        let copy = mtg_art_core::history::FoundCopy {
            url: url.into(),
            page: page.map(Into::into),
            site: Some(site.key().into()),
            size: Some(mtg_art_core::imagesize::ImageSize { width, height: 900 }),
            whole_card: false,
        };
        history.remember_found_copy(KARN_ART, &copy).unwrap();
    }
    let in_use = mtg_art_core::history::FoundByHand {
        url: artstation.clone(),
        page: Some("https://www.artstation.com/artwork/karn".into()),
    };
    history.remember_found_by_hand(KARN_ART, &in_use).unwrap();
    let web_file = out.path().join("web/Karn, Scion of Urza [DOM] {1}.jpg");
    std::fs::create_dir_all(web_file.parent().unwrap()).unwrap();
    std::fs::write(&web_file, jpeg(&art)).unwrap();

    let saved_now = mtg_art_core::engine::SavedFile {
        path: web_file.to_string_lossy().into_owned(),
        face: target.face.name.clone(),
        face_index: 0,
        source: ArtSource::Web,
        set: "DOM".into(),
        number: "1".into(),
        artist: target.face.artist.clone(),
        size: Some(mtg_art_core::imagesize::ImageSize {
            width: 1200,
            height: 900,
        }),
        page: None,
        site: Some(manual::Site::Artstation),
        split_half: false,
        whole_card: false,
        url: Some(artstation.clone()),
        illustration: Some(KARN_ART.into()),
    };

    let known = known::known_sources(&http, Some(&history), &target, &settings, &saved_now).await;
    let seen: Vec<_> = known
        .iter()
        .map(|k| {
            let size = k.size.map(|size| (size.width, size.height));
            (k.source, k.site, k.host.as_deref(), size, k.current)
        })
        .collect();
    // MTGPics' and Scryfall's sizes are read from the start of their images.
    assert_eq!(
        seen,
        [
            (ArtSource::Mtgpics, None, None, Some((1600, 1200)), false),
            (ArtSource::Scryfall, None, None, Some((626, 457)), false),
            (
                ArtSource::Web,
                Some(manual::Site::Artstation),
                Some("artstation.com"),
                Some((1200, 900)),
                true
            ),
            (
                ArtSource::Web,
                Some(manual::Site::Lens),
                Some("cdn.example"),
                Some((1000, 900)),
                false
            ),
        ]
    );
    // And noted, so they aren't read again.
    assert_eq!(history.image_size(&scryfall).unwrap().map(|size| size.width), Some(626));
    let artstation_copy = known[2].copy;
    // Without the log, only Scryfall is known.
    let without = known::known_sources(&http, None, &target, &settings, &saved_now).await;
    assert_eq!(without.len(), 1);

    // Back to MTGPics: the found copy's file goes, and later runs stop saving it.
    let destination = |replace| manual::Destination {
        settings: &settings,
        list_folder: None,
        replace,
    };
    let (file, replaced) = known::save_from(
        &http,
        Some(&history),
        &target,
        destination(Some(&web_file)),
        ArtSource::Mtgpics,
        None,
    )
    .await
    .unwrap();
    assert_eq!(
        relative(&file.path, out.path()),
        "mtgpics/Karn, Scion of Urza [DOM] {1}.jpg"
    );
    assert_eq!((file.source, file.page.as_deref()), (ArtSource::Mtgpics, None));
    // Where MTGPics has it, and still the same artwork.
    assert_eq!(file.url.as_deref(), Some(mtgpics.as_str()));
    assert_eq!(file.illustration.as_deref(), Some(KARN_ART));
    assert_eq!(file.site, None);
    assert_eq!(replaced.as_deref(), Some(web_file.to_string_lossy().as_ref()));
    assert!(!web_file.exists());
    assert_eq!(history.found_by_hand(KARN_ART).unwrap(), None);
    // Every found copy is still offered, none of them saved now.
    let known = known::known_sources(&http, Some(&history), &target, &settings, &file).await;
    assert_eq!(known.len(), 4);
    assert!(known[0].current && !known[2].current);

    // And back to the ArtStation copy, downloaded again from where it was.
    let mtgpics_file = std::path::PathBuf::from(&file.path);
    let (file, _) = known::save_from(
        &http,
        Some(&history),
        &target,
        destination(Some(&mtgpics_file)),
        ArtSource::Web,
        artstation_copy,
    )
    .await
    .unwrap();
    assert_eq!(
        relative(&file.path, out.path()),
        "web/Karn, Scion of Urza [DOM] {1}.jpg"
    );
    assert_eq!(file.page.as_deref(), Some("https://www.artstation.com/artwork/karn"));
    assert_eq!(file.url.as_deref(), Some(artstation.as_str()));
    assert_eq!(file.site, Some(manual::Site::Artstation));
    assert_eq!(file.size.map(|s| s.width), Some(1200));
    assert!(!mtgpics_file.exists());
    assert_eq!(history.found_by_hand(KARN_ART).unwrap(), Some(in_use));
}

/// A card as Scryfall has it, saved as fixture `name`, its image links
/// pointed at the mock CDN, which serves `crop` as its art crop.
async fn scryfall_card(servers: &Servers, name: &str, crop: &[u8]) -> Value {
    let json = String::from_utf8(fixture(name)).unwrap();
    let card: Value = serde_json::from_str(&json.replace("https://cards.scryfall.io", &servers.cdn.uri())).unwrap();
    let at = card["image_uris"]["art_crop"].as_str().unwrap();
    Servers::image(&servers.cdn, reqwest::Url::parse(at).unwrap().path(), crop).await;
    Mock::given(method("POST"))
        .and(path("/cards/collection"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "data": [card], "not_found": [] })))
        .mount(&servers.scryfall)
        .await;
    card
}

#[tokio::test]
async fn saves_a_split_cards_halves_from_mtgpics_or_the_whole_card_from_scryfall() {
    let servers = Servers::start().await;
    // Fire // Ice from Modern Horizons 2: a split card, with a painting per half.
    scryfall_card(&servers, "card_mh2_290.json", JPEG).await;
    let input = || RunInput::List {
        text: "Fire // Ice (MH2) 290".into(),
        folder: None,
    };
    let saved_in = |out: &Path| -> Vec<String> { walk(out).iter().map(|file| relative(file, out)).collect() };

    // Scryfall gives the halves one artwork, which each half's image is of.
    const FIRE_ICE_ART: &str = "511174a2-18dc-4582-9de1-c04871eb77de";

    // MTGPics has neither half: the whole card, as Scryfall has it.
    let out = tempfile::tempdir().unwrap();
    let (summary, jobs) = run_to_end(&servers.http(), input(), &settings(out.path())).await;
    assert_eq!((summary.done, summary.scryfall_files), (1, 1));
    assert_eq!(saved_in(out.path()), ["scryfall/Split/Fire - Ice [MH2] {290}.jpg"]);
    let JobStatus::Done { files, .. } = &jobs[0].1 else {
        panic!("{jobs:?}");
    };
    assert_eq!(files[0].illustration.as_deref(), Some(FIRE_ICE_ART));
    assert!(files[0]
        .url
        .as_deref()
        .is_some_and(|url| url.starts_with(&servers.cdn.uri()) && url.contains("/art_crop/")));

    // MTGPics has a painting for each half, Fire's first: one image each, as
    // a two-faced card has.
    servers.mtgpics_page("mh2290", fixture("card_mh2290.html")).await;
    Servers::image(&servers.mtgpics, "/pics/art/ivg/032.jpg", JPEG).await;
    Servers::image(&servers.mtgpics, "/pics/art/ivg/091.jpg", PNG).await;
    let out = tempfile::tempdir().unwrap();
    let (summary, jobs) = run_to_end(&servers.http(), input(), &settings(out.path())).await;
    assert_eq!((summary.done, summary.mtgpics_files), (1, 2));
    assert_eq!(
        saved_in(out.path()),
        [
            "mtgpics/Split/Fire [MH2] {290}.jpg",
            "mtgpics/Split/Ice [MH2] {290}.png"
        ]
    );
    let JobStatus::Done { files, missing } = &jobs[0].1 else {
        panic!("{jobs:?}");
    };
    let faces: Vec<_> = files
        .iter()
        .map(|f| (f.face_index, f.face.as_str(), f.split_half))
        .collect();
    assert_eq!(faces, [(0, "Fire", true), (1, "Ice", true)]);
    assert!(missing.is_empty());
    // Each half's own picture's address, and the artwork without the half's number.
    let mtgpics = servers.mtgpics.uri();
    let sources: Vec<_> = files
        .iter()
        .map(|f| (f.url.clone(), f.illustration.as_deref()))
        .collect();
    assert_eq!(
        sources,
        [
            (Some(format!("{mtgpics}/pics/art/ivg/032.jpg")), Some(FIRE_ICE_ART)),
            (Some(format!("{mtgpics}/pics/art/ivg/091.jpg")), Some(FIRE_ICE_ART)),
        ]
    );
}

#[tokio::test]
async fn later_runs_save_a_copy_the_user_found_of_a_split_card_saved_whole() {
    let servers = Servers::start().await;
    // Fire // Ice, saved whole from Scryfall, and a larger copy of the whole
    // card the user found for it.
    let whole = painting(1600, 700, 31);
    let crop =
        whole
            .crop_imm(160, 70, 1280, 1280 * 280 / 808)
            .resize_exact(808, 280, image::imageops::FilterType::Triangle);
    scryfall_card(&servers, "card_mh2_290.json", &jpeg(&crop)).await;
    Servers::image(&servers.cdn, "/found/fire-ice.jpg", &jpeg(&whole)).await;
    // MTGPics isn't asked about the halves.
    Mock::given(method("GET"))
        .and(path("/card"))
        .respond_with(ResponseTemplate::new(404))
        .expect(0)
        .mount(&servers.mtgpics)
        .await;
    let dir = tempfile::tempdir().unwrap();
    let history = History::open(&dir.path().join("history.sqlite")).unwrap();
    let found = FoundByHand {
        url: format!("{}/found/fire-ice.jpg", servers.cdn.uri()),
        page: None,
    };
    history
        .remember_found_by_hand("511174a2-18dc-4582-9de1-c04871eb77de", &found)
        .unwrap();

    let out = tempfile::tempdir().unwrap();
    let summary = run(
        &servers.http(),
        RunInput::List {
            text: "Fire // Ice (MH2) 290".into(),
            folder: None,
        },
        &settings(out.path()),
        Local {
            cards: None,
            history: Some(&history),
            ..Local::default()
        },
        &CancellationToken::new(),
        None,
        &|_| {},
    )
    .await;
    assert_eq!((summary.done, summary.web_files), (1, 1));
    let saved: Vec<_> = walk(out.path()).iter().map(|file| relative(file, out.path())).collect();
    assert_eq!(saved, ["web/Split/Fire - Ice [MH2] {290}.jpg"]);
}

#[tokio::test]
async fn saves_a_split_card_whole_when_mtgpics_files_one_image_under_both_halves() {
    let servers = Servers::start().await;
    // Bottomless Pool // Locker Room, a Room: MTGPics lists `dsk/043` and
    // `dsk/1009` for its halves, and both are the whole card's image.
    scryfall_card(&servers, "card_dsk_43.json", JPEG).await;
    servers.mtgpics_page("dsk043", fixture("card_dsk043.html")).await;
    Servers::image(&servers.mtgpics, "/pics/art/dsk/043.jpg", JPEG).await;
    Servers::image(&servers.mtgpics, "/pics/art/dsk/1009.jpg", JPEG).await;

    let out = tempfile::tempdir().unwrap();
    let input = RunInput::List {
        text: "Bottomless Pool // Locker Room (DSK) 43".into(),
        folder: None,
    };
    let (summary, jobs) = run_to_end(&servers.http(), input, &settings(out.path())).await;
    assert_eq!((summary.done, summary.mtgpics_files), (1, 1));
    let saved: Vec<_> = walk(out.path()).iter().map(|file| relative(file, out.path())).collect();
    assert_eq!(saved, ["mtgpics/Split/Bottomless Pool - Locker Room [DSK] {43}.jpg"]);
    let JobStatus::Done { files, missing } = &jobs[0].1 else {
        panic!("{jobs:?}");
    };
    // One picture of the whole card: not a half.
    assert_eq!(
        (files[0].face.as_str(), files[0].face_index, files[0].split_half),
        ("Bottomless Pool // Locker Room", 0, false)
    );
    assert!(missing.is_empty());
}

#[tokio::test]
async fn puts_a_split_cards_paintings_under_the_halves_they_belong_to() {
    let servers = Servers::start().await;
    // Fire // Ice from Dominaria Remastered: its MTGPics page lists Ice's
    // painting (`apo/129`) before Fire's (`apo/128`). Scryfall's art crop
    // shows Fire on the left and Ice on the right.
    let (fire, ice) = (painting(1000, 680, 21), painting(960, 652, 22));
    let part = |art: &image::DynamicImage| {
        let (w, h) = (art.width(), art.height());
        art.crop_imm(w / 10, h / 10, w * 8 / 10, h * 8 / 10)
            .resize_exact(404, 280, image::imageops::FilterType::Triangle)
            .to_rgb8()
    };
    let mut crop = image::RgbImage::new(808, 280);
    image::imageops::overlay(&mut crop, &part(&fire), 0, 0);
    image::imageops::overlay(&mut crop, &part(&ice), 404, 0);
    scryfall_card(
        &servers,
        "card_dmr_215.json",
        &jpeg(&image::DynamicImage::ImageRgb8(crop)),
    )
    .await;
    servers.mtgpics_page("dmr215", fixture("card_dmr215.html")).await;
    Servers::image(&servers.mtgpics, "/pics/art/apo/129.jpg", &jpeg(&ice)).await;
    Servers::image(&servers.mtgpics, "/pics/art/apo/128.jpg", &jpeg(&fire)).await;

    let out = tempfile::tempdir().unwrap();
    let input = RunInput::List {
        text: "Fire // Ice (DMR) 215".into(),
        folder: None,
    };
    let (_, jobs) = run_to_end(&servers.http(), input, &settings(out.path())).await;
    let JobStatus::Done { files, missing } = &jobs[0].1 else {
        panic!("{jobs:?}");
    };
    assert!(missing.is_empty());
    // Each half's own painting, under its own name and artist.
    let saved: Vec<_> = files
        .iter()
        .map(|f| {
            let width = image::image_dimensions(&f.path).unwrap().0;
            (f.face.as_str(), f.artist.as_str(), width, relative(&f.path, out.path()))
        })
        .collect();
    assert_eq!(
        saved,
        [
            (
                "Fire",
                "David Martin",
                1000,
                "mtgpics/Split/Fire [DMR] {215}.jpg".to_owned()
            ),
            (
                "Ice",
                "Franz Vohwinkel",
                960,
                "mtgpics/Split/Ice [DMR] {215}.jpg".to_owned()
            ),
        ]
    );
    // Each picture's address went with it.
    let urls: Vec<_> = files.iter().map(|f| f.url.clone()).collect();
    let mtgpics = servers.mtgpics.uri();
    assert_eq!(
        urls,
        [
            Some(format!("{mtgpics}/pics/art/apo/128.jpg")),
            Some(format!("{mtgpics}/pics/art/apo/129.jpg")),
        ]
    );
}

fn gzip(bytes: &[u8]) -> Vec<u8> {
    use std::io::Write;
    let mut encoder = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::fast());
    encoder.write_all(bytes).unwrap();
    encoder.finish().unwrap()
}

async fn mtgjson_file(servers: &Servers, at: &str, fixture_name: &str) {
    Mock::given(method("GET"))
        .and(path(at))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(gzip(&fixture(fixture_name))))
        .mount(&servers.cdn)
        .await;
}

#[tokio::test]
async fn downloads_a_precon_decks_printings_into_a_folder_named_for_it() {
    let servers = Servers::start().await;
    mtgjson_file(
        &servers,
        "/decks/AbzanArmor_TDC.json.gz",
        "mtgjson_deck_AbzanArmor_TDC.json",
    )
    .await;
    let out = tempfile::tempdir().unwrap();
    let settings = Settings {
        list_folders: true,
        ..settings(out.path())
    };
    let events = Mutex::new(Vec::new());
    let emit = |event: RunEvent| events.lock().unwrap().push(event);
    let input = RunInput::Deck {
        file_name: "AbzanArmor_TDC".into(),
        folder: Some("Abzan Armor".into()),
    };
    run(
        &servers.http(),
        input,
        &settings,
        Local::default(),
        &CancellationToken::new(),
        None,
        &emit,
    )
    .await;

    let events = events.into_inner().unwrap();
    let RunEvent::Planned { jobs, folder, .. } = &events[0] else {
        panic!("{events:?}");
    };
    assert_eq!(Path::new(folder), out.path().join("Abzan Armor"));
    let lines: Vec<_> = jobs.iter().map(|job| job.line.as_str()).collect();
    assert_eq!(
        lines,
        [
            "Felothar the Steadfast (TDC) 4",
            "Betor, Ancestor's Voice (TDC) 1",
            "Protector of the Wastes (TDC) 14",
            "Reunion of the House (TDC) 15",
        ]
    );
    // Each printing is asked for by its set and number, not its name.
    let asked: Vec<Value> = servers
        .scryfall
        .received_requests()
        .await
        .unwrap()
        .iter()
        .filter(|request| request.url.path() == "/cards/collection")
        .flat_map(|request| {
            request.body_json::<Value>().unwrap()["identifiers"]
                .as_array()
                .unwrap()
                .clone()
        })
        .collect();
    assert_eq!(asked[0], json!({ "set": "tdc", "collector_number": "4" }));
    assert_eq!(asked.len(), 4);
}

#[tokio::test]
async fn refuses_a_deck_name_that_is_not_mtgjsons() {
    let servers = Servers::start().await;
    let out = tempfile::tempdir().unwrap();
    let input = RunInput::Deck {
        file_name: "../../SetList".into(),
        folder: None,
    };
    let (summary, jobs) = run_to_end(&servers.http(), input, &settings(out.path())).await;
    assert_eq!(summary.jobs, 0);
    assert!(jobs.is_empty());
    assert!(servers.cdn.received_requests().await.unwrap().is_empty());
}

/// A product photo: a dark box on a white backdrop.
fn product_photo() -> image::DynamicImage {
    let mut photo = image::RgbImage::from_pixel(300, 420, image::Rgb([255, 255, 255]));
    for y in 30..390 {
        for x in 40..260 {
            photo.put_pixel(x, y, image::Rgb([40, 30, 60]));
        }
    }
    image::DynamicImage::ImageRgb8(photo)
}

#[tokio::test]
async fn lists_precons_and_cuts_their_boxes_out_of_tcgplayers_photos() {
    let servers = Servers::start().await;
    mtgjson_file(&servers, "/SetList.json.gz", "mtgjson_set_list.json").await;
    mtgjson_file(&servers, "/DeckList.json.gz", "mtgjson_deck_list.json").await;
    Servers::image(
        &servers.cdn,
        "/product/619664_in_1000x1000.jpg",
        &jpeg(&product_photo()),
    )
    .await;
    let http = servers.http();
    let dir = tempfile::tempdir().unwrap();
    let decks = Decks::open(dir.path().to_owned());

    let found = decks.search(&http, "set:tdc abzan", 10).await.unwrap();
    assert_eq!(found.total, 1);
    assert_eq!(found.decks[0].set_name, "Tarkir: Dragonstorm Commander");
    assert!(found.decks[0].has_box);

    let saved = decks.box_image(&http, "AbzanArmor_TDC").await.unwrap().unwrap();
    let cut = image::open(&saved).unwrap().to_rgba8();
    // Cropped to the box, without the backdrop.
    assert_eq!(cut.dimensions(), (220, 360));
    assert!(cut.pixels().all(|pixel| pixel[3] > 0));
    // Asked for once.
    assert_eq!(decks.box_image(&http, "AbzanArmor_TDC").await.unwrap(), Some(saved));
    let photos = servers
        .cdn
        .received_requests()
        .await
        .unwrap()
        .iter()
        .filter(|request| request.url.path().starts_with("/product/"))
        .count();
    assert_eq!(photos, 1);

    // The catalog is kept: a second start reads it rather than MTGJSON.
    let again = Decks::open(dir.path().to_owned());
    let lists_before = servers.cdn.received_requests().await.unwrap().len();
    assert_eq!(again.search(&http, "", 100).await.unwrap().total, 15);
    assert_eq!(servers.cdn.received_requests().await.unwrap().len(), lists_before);
}

#[tokio::test]
async fn takes_a_box_tcgplayer_has_no_picture_of_from_cardtraders_page() {
    let servers = Servers::start().await;
    mtgjson_file(&servers, "/SetList.json.gz", "mtgjson_set_list.json").await;
    mtgjson_file(&servers, "/DeckList.json.gz", "mtgjson_deck_list.json").await;
    let page = String::from_utf8(fixture("cardtrader_blueprint.html"))
        .unwrap()
        .replace("https://www.cardtrader.com", &servers.cardtrader.uri());
    Mock::given(method("GET"))
        .and(path("/en-US/cards/405094"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(page, "text/html; charset=utf-8"))
        .mount(&servers.cardtrader)
        .await;
    Servers::image(
        &servers.cardtrader,
        "/uploads/blueprints/image/405094/405094-the-hobbit-welcome-deck-black-commander-the-hobbit.jpg",
        &jpeg(&product_photo()),
    )
    .await;
    let http = servers.http();
    let dir = tempfile::tempdir().unwrap();
    let decks = Decks::open(dir.path().to_owned());

    let found = decks.search(&http, "s:hob", 10).await.unwrap();
    assert_eq!(found.decks[0].name, "Black Deck");
    assert!(found.decks[0].has_box);

    let saved = decks.box_image(&http, "BlackDeck_HOB").await.unwrap().unwrap();
    // Named for the shop, so a TCGplayer id the same as CardTrader's can't share it.
    assert_eq!(saved.file_name().unwrap(), "cardtrader-405094.png");
    let cut = image::open(&saved).unwrap().to_rgba8();
    assert_eq!(cut.dimensions(), (220, 360));
    assert_eq!(decks.box_image(&http, "BlackDeck_HOB").await.unwrap(), Some(saved));
    // The page and the picture, once each; TCGplayer isn't asked.
    assert_eq!(servers.cardtrader.received_requests().await.unwrap().len(), 2);
    let tcgplayer = servers.cdn.received_requests().await.unwrap();
    assert!(!tcgplayer
        .iter()
        .any(|request| request.url.path().starts_with("/product/")));
}

/// Pixel Perfect's product shot, where the store's page for it says it is.
const PIXEL_PERFECT_SHOT: &str = "/public/assets/user/10751401/image/bb6268a9416767e40ce3490e92042b94.png";

#[tokio::test]
async fn shows_a_secret_lair_drop_by_the_stores_product_shot_kept_whole() {
    let servers = Servers::start().await;
    mtgjson_file(&servers, "/SetList.json.gz", "mtgjson_set_list.json").await;
    mtgjson_file(&servers, "/DeckList.json.gz", "mtgjson_deck_list.json").await;
    let page = String::from_utf8(fixture("secret_lair_product.html"))
        .unwrap()
        .replace("https://cdn-prod.scalefast.com", &servers.cdn.uri());
    Mock::given(method("GET"))
        .and(path("/us/product/1018598"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(page, "text/html; charset=utf-8"))
        .mount(&servers.secret_lair)
        .await;
    Servers::image(&servers.cdn, PIXEL_PERFECT_SHOT, &jpeg(&product_photo())).await;
    Servers::image(
        &servers.cdn,
        "/product/586952_in_1000x1000.jpg",
        &jpeg(&product_photo()),
    )
    .await;
    let http = servers.http();
    let dir = tempfile::tempdir().unwrap();
    let decks = Decks::open(dir.path().to_owned());

    let saved = decks.box_image(&http, "PixelPerfect_SLD").await.unwrap().unwrap();
    assert_eq!(saved.file_name().unwrap(), "secretlair-1018598.png");
    // Whole: nothing is cut from a product shot.
    assert_eq!(image::open(&saved).unwrap().to_rgba8().dimensions(), (300, 420));
    // TCGplayer's box isn't asked for.
    let cdn = servers.cdn.received_requests().await.unwrap();
    assert!(!cdn.iter().any(|request| request.url.path().starts_with("/product/")));
}

/// Pixel Perfect's page at the store, its product shot on the mock CDN.
async fn pixel_perfect_page(servers: &Servers) {
    let page = String::from_utf8(fixture("secret_lair_product.html"))
        .unwrap()
        .replace("https://cdn-prod.scalefast.com", &servers.cdn.uri());
    Mock::given(method("GET"))
        .and(path("/us/product/1018598"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(page, "text/html; charset=utf-8"))
        .mount(&servers.secret_lair)
        .await;
}

/// The store's list of drops, with Pixel Perfect's picture `image`, on the mock CDN.
async fn listed_pixel_perfect(servers: &Servers, image: Option<String>) {
    let list = json!({
        "meta": { "date": "2026-12-01", "mtgjson": "5.3.0+20261107" },
        "data": { "PixelPerfect_SLD": { "secretLairId": "1018598", "image": image, "checked": "2026-12-01" } }
    });
    Mock::given(method("GET"))
        .and(path("/secret-lair.json"))
        .respond_with(ResponseTemplate::new(200).set_body_json(list))
        .mount(&servers.cdn)
        .await;
}

#[tokio::test]
async fn takes_a_listed_drops_product_shot_without_reading_its_page() {
    let servers = Servers::start().await;
    mtgjson_file(&servers, "/SetList.json.gz", "mtgjson_set_list.json").await;
    mtgjson_file(&servers, "/DeckList.json.gz", "mtgjson_deck_list.json").await;
    listed_pixel_perfect(&servers, Some(format!("{}{PIXEL_PERFECT_SHOT}", servers.cdn.uri()))).await;
    Servers::image(&servers.cdn, PIXEL_PERFECT_SHOT, &jpeg(&product_photo())).await;
    let http = servers.http();
    let dir = tempfile::tempdir().unwrap();
    let decks = Decks::open(dir.path().to_owned());

    let saved = decks.box_image(&http, "PixelPerfect_SLD").await.unwrap().unwrap();
    assert_eq!(saved.file_name().unwrap(), "secretlair-1018598.png");
    assert!(servers.secret_lair.received_requests().await.unwrap().is_empty());
}

#[tokio::test]
async fn reads_a_drops_page_when_its_picture_isnt_where_the_list_says() {
    let servers = Servers::start().await;
    mtgjson_file(&servers, "/SetList.json.gz", "mtgjson_set_list.json").await;
    mtgjson_file(&servers, "/DeckList.json.gz", "mtgjson_deck_list.json").await;
    // Moved: the mock answers 404 where the list says it is.
    listed_pixel_perfect(&servers, Some(format!("{}/public/assets/moved.png", servers.cdn.uri()))).await;
    pixel_perfect_page(&servers).await;
    Servers::image(&servers.cdn, PIXEL_PERFECT_SHOT, &jpeg(&product_photo())).await;
    let http = servers.http();
    let dir = tempfile::tempdir().unwrap();
    let decks = Decks::open(dir.path().to_owned());

    let saved = decks.box_image(&http, "PixelPerfect_SLD").await.unwrap().unwrap();
    assert_eq!(saved.file_name().unwrap(), "secretlair-1018598.png");
    assert_eq!(servers.secret_lair.received_requests().await.unwrap().len(), 1);
}

#[tokio::test]
async fn takes_a_drops_box_when_the_list_says_its_page_names_no_picture() {
    let servers = Servers::start().await;
    mtgjson_file(&servers, "/SetList.json.gz", "mtgjson_set_list.json").await;
    mtgjson_file(&servers, "/DeckList.json.gz", "mtgjson_deck_list.json").await;
    listed_pixel_perfect(&servers, None).await;
    Servers::image(
        &servers.cdn,
        "/product/586952_in_1000x1000.jpg",
        &jpeg(&product_photo()),
    )
    .await;
    let http = servers.http();
    let dir = tempfile::tempdir().unwrap();
    let decks = Decks::open(dir.path().to_owned());

    let saved = decks.box_image(&http, "PixelPerfect_SLD").await.unwrap().unwrap();
    assert_eq!(saved.file_name().unwrap(), "586952.png");
    assert!(servers.secret_lair.received_requests().await.unwrap().is_empty());
}

#[tokio::test]
async fn brings_secret_lairs_list_up_to_date_reading_only_the_pages_it_needs() {
    let servers = Servers::start().await;
    mtgjson_file(&servers, "/DeckList.json.gz", "mtgjson_deck_list.json").await;
    pixel_perfect_page(&servers).await;
    let http = servers.http();
    let drop = |id: &str, image: Option<&str>, checked: &str| ListedDrop {
        secret_lair_id: id.into(),
        image: image.map(str::to_owned),
        checked: checked.into(),
    };
    // Rise of the Polygons' page named no picture yesterday; Pixel Perfect's isn't known.
    let list = SecretLairList {
        meta: ListMeta {
            date: "2026-11-30".into(),
            mtgjson: Some("5.3.0+20261106".into()),
        },
        data: [
            ("RiseOfThePolygons_SLD".to_owned(), drop("1256026", None, "2026-11-30")),
            (
                "Gone_SLD".to_owned(),
                drop("1", Some("https://cdn.test/a.png"), "2026-01-01"),
            ),
        ]
        .into(),
    };

    let update = secret_lair::update(&http, list, "2026-12-01").await.unwrap();
    assert_eq!(update.read, 1);
    assert!(update.failed.is_empty());
    let shot = format!("{}{PIXEL_PERFECT_SHOT}", servers.cdn.uri());
    assert_eq!(
        update.list.data["PixelPerfect_SLD"],
        drop("1018598", Some(&shot), "2026-12-01")
    );
    assert_eq!(
        update.list.data["RiseOfThePolygons_SLD"],
        drop("1256026", None, "2026-11-30")
    );
    // A drop MTGJSON no longer lists is left out.
    assert!(!update.list.data.contains_key("Gone_SLD"));
    assert_eq!(update.list.meta.date, "2026-12-01");
    assert_eq!(update.list.meta.mtgjson.as_deref(), Some("5.3.0+20261107"));

    // A week on, Rise of the Polygons' page is read again: still no picture, so only its
    // date changes. Nothing else is read.
    let again = secret_lair::update(&http, update.list.clone(), "2026-12-07")
        .await
        .unwrap();
    assert_eq!(again.read, 1);
    assert_eq!(again.list.data["RiseOfThePolygons_SLD"].checked, "2026-12-07");
    assert_eq!(servers.secret_lair.received_requests().await.unwrap().len(), 2);
    // A day with nothing to read changes nothing, its date included.
    let quiet = secret_lair::update(&http, again.list.clone(), "2026-12-08")
        .await
        .unwrap();
    assert_eq!(quiet.read, 0);
    assert_eq!(quiet.list, again.list);
}

#[tokio::test]
async fn falls_back_to_a_drops_box_when_the_store_has_no_picture_of_it() {
    let servers = Servers::start().await;
    mtgjson_file(&servers, "/SetList.json.gz", "mtgjson_set_list.json").await;
    mtgjson_file(&servers, "/DeckList.json.gz", "mtgjson_deck_list.json").await;
    // The store has no page for either drop: the mock answers 404.
    Servers::image(
        &servers.cdn,
        "/product/586952_in_1000x1000.jpg",
        &jpeg(&product_photo()),
    )
    .await;
    let http = servers.http();
    let dir = tempfile::tempdir().unwrap();
    let decks = Decks::open(dir.path().to_owned());

    let saved = decks.box_image(&http, "PixelPerfect_SLD").await.unwrap().unwrap();
    assert_eq!(saved.file_name().unwrap(), "586952.png");
    assert_eq!(image::open(&saved).unwrap().to_rgba8().dimensions(), (220, 360));
    // Rise of the Polygons has nothing to fall back on.
    assert_eq!(decks.box_image(&http, "RiseOfThePolygons_SLD").await.unwrap(), None);
    assert_eq!(servers.secret_lair.received_requests().await.unwrap().len(), 2);
}

#[tokio::test]
async fn leaves_a_box_without_a_picture_when_cardtraders_page_names_none_of_its_own() {
    let servers = Servers::start().await;
    mtgjson_file(&servers, "/SetList.json.gz", "mtgjson_set_list.json").await;
    mtgjson_file(&servers, "/DeckList.json.gz", "mtgjson_deck_list.json").await;
    // The page's picture is on CardTrader's real site, not the one it was read from.
    let page = String::from_utf8(fixture("cardtrader_blueprint.html")).unwrap();
    Mock::given(method("GET"))
        .and(path("/en-US/cards/405094"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(page, "text/html; charset=utf-8"))
        .mount(&servers.cardtrader)
        .await;
    let http = servers.http();
    let dir = tempfile::tempdir().unwrap();
    let decks = Decks::open(dir.path().to_owned());

    assert_eq!(decks.box_image(&http, "BlackDeck_HOB").await.unwrap(), None);
    // Not asked again this session.
    assert_eq!(decks.box_image(&http, "BlackDeck_HOB").await.unwrap(), None);
    assert_eq!(servers.cardtrader.received_requests().await.unwrap().len(), 1);
}

/// Runs to the end with `local`, returning every event.
async fn run_events(http: &Http, input: RunInput, settings: &Settings, local: Local<'_>) -> Vec<RunEvent> {
    let events = Mutex::new(Vec::new());
    let emit = |event: RunEvent| events.lock().unwrap().push(event);
    run(http, input, settings, local, &CancellationToken::new(), None, &emit).await;
    let events = events.into_inner().unwrap();
    assert!(matches!(events.last(), Some(RunEvent::Finished { .. })));
    events
}

/// Every job's final status, by id.
fn final_statuses(events: &[RunEvent]) -> Vec<(u32, JobStatus)> {
    let mut finals: Vec<(u32, JobStatus)> = Vec::new();
    for event in events {
        if let RunEvent::Job { id, status } = event {
            finals.retain(|(seen, _)| seen != id);
            finals.push((*id, status.clone()));
        }
    }
    finals.sort_by_key(|(id, _)| *id);
    finals
}

fn full_card_settings(out: &Path, mode: FullCardMode, query: &str) -> Settings {
    Settings {
        full_card: mode,
        full_card_query: query.into(),
        ..settings(out)
    }
}

/// A page of Scryfall search results holding `cards`.
fn search_page(cards: Vec<Value>) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_json(json!({
        "object": "list", "total_cards": cards.len(), "has_more": false, "data": cards,
    }))
}

#[tokio::test]
async fn saves_the_full_card_of_cards_the_query_matches() {
    let servers = Servers::start().await;
    let out = tempfile::tempdir().unwrap();
    Mock::given(method("POST"))
        .and(path("/cards/collection"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "data": [servers.card("Karn"), servers.card("Agadeem")], "not_found": [],
        })))
        .mount(&servers.scryfall)
        .await;
    // Both cards are asked about in one search; only Karn matches.
    Mock::given(method("GET"))
        .and(path("/cards/search"))
        .and(query_param(
            "q",
            r#"(border:borderless) (set:dom cn:"1" or set:znr cn:"90")"#,
        ))
        .and(query_param("unique", "prints"))
        .respond_with(search_page(vec![servers.card("Karn")]))
        .expect(1)
        .mount(&servers.scryfall)
        .await;
    // Karn's art isn't looked for on MTGPics.
    Mock::given(method("GET"))
        .and(path("/card"))
        .and(query_param("ref", "dom001"))
        .respond_with(ResponseTemplate::new(500))
        .expect(0)
        .mount(&servers.mtgpics)
        .await;
    servers.mtgpics_page("znr090", fixture("card_znr090.html")).await;
    Servers::image(&servers.mtgpics, "/pics/art/znr/090.jpg", JPEG).await;
    Mock::given(method("GET"))
        .and(path_regex("^/png/"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(PNG.to_vec(), "image/png"))
        .mount(&servers.cdn)
        .await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(JPEG.to_vec(), "image/jpeg"))
        .mount(&servers.cdn)
        .await;

    let events = run_events(
        &servers.http(),
        RunInput::List {
            text: "Karn, Scion of Urza (DOM) 1\nAgadeem's Awakening (ZNR) 90\n".into(),
            folder: None,
        },
        &full_card_settings(out.path(), FullCardMode::Always, "border:borderless"),
        Local::default(),
    )
    .await;
    let finals = final_statuses(&events);
    let JobStatus::Done { files, .. } = &finals[0].1 else {
        panic!("{:?}", finals[0])
    };
    assert_eq!(files.len(), 1);
    assert_eq!(files[0].source, ArtSource::Scryfall);
    assert!(files[0].whole_card);
    assert_eq!(
        relative(&files[0].path, out.path()),
        "scryfall/Karn, Scion of Urza [DOM] {1}.png"
    );
    // The card the query doesn't match gets its art as usual.
    let JobStatus::Done { files, .. } = &finals[1].1 else {
        panic!("{:?}", finals[1])
    };
    assert_eq!(files[0].source, ArtSource::Mtgpics);
    assert!(files.iter().all(|file| !file.whole_card));
}

#[tokio::test]
async fn saves_the_full_card_only_for_faces_mtgpics_has_no_art_of() {
    let servers = Servers::start().await;
    let out = tempfile::tempdir().unwrap();
    Mock::given(method("POST"))
        .and(path("/cards/collection"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "data": [servers.card("Agadeem")], "not_found": [],
        })))
        .mount(&servers.scryfall)
        .await;
    Mock::given(method("GET"))
        .and(path("/cards/search"))
        .and(query_param("q", r#"(border:borderless) (set:znr cn:"90")"#))
        .respond_with(search_page(vec![servers.card("Agadeem")]))
        .expect(1)
        .mount(&servers.scryfall)
        .await;
    // MTGPics has the front's art, but the back's image is gone.
    servers.mtgpics_page("znr090", fixture("card_znr090.html")).await;
    Servers::image(&servers.mtgpics, "/pics/art/znr/090.jpg", JPEG).await;
    Mock::given(method("GET"))
        .and(path_regex("^/png/"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(PNG.to_vec(), "image/png"))
        .mount(&servers.cdn)
        .await;
    // Scryfall's art crop isn't wanted.
    Mock::given(method("GET"))
        .and(path_regex("^/art_crop/"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(JPEG.to_vec(), "image/jpeg"))
        .expect(0)
        .mount(&servers.cdn)
        .await;

    let events = run_events(
        &servers.http(),
        RunInput::List {
            text: "Agadeem's Awakening (ZNR) 90\n".into(),
            folder: None,
        },
        &full_card_settings(out.path(), FullCardMode::IfNoMtgpics, "border:borderless"),
        Local::default(),
    )
    .await;
    let finals = final_statuses(&events);
    let JobStatus::Done { files, missing } = &finals[0].1 else {
        panic!("{:?}", finals[0])
    };
    assert!(missing.is_empty());
    let saved: Vec<_> = files
        .iter()
        .map(|file| (file.source, file.whole_card, relative(&file.path, out.path())))
        .collect();
    assert_eq!(
        saved,
        [
            (
                ArtSource::Mtgpics,
                false,
                "mtgpics/MDFC Front/Agadeem's Awakening [ZNR] {90}.jpg".to_owned()
            ),
            (
                ArtSource::Scryfall,
                true,
                "scryfall/MDFC Back/Agadeem, the Undercrypt [ZNR] {90}.png".to_owned()
            ),
        ]
    );
}

#[tokio::test]
async fn asks_about_a_card_a_misspelt_line_found_on_its_own() {
    let servers = Servers::start().await;
    let out = tempfile::tempdir().unwrap();
    Mock::given(method("POST"))
        .and(path("/cards/collection"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "data": [], "not_found": [{ "name": "Karn Scion of Urza", "set": "dom" }],
        })))
        .mount(&servers.scryfall)
        .await;
    Mock::given(method("GET"))
        .and(path("/cards/named"))
        .respond_with(ResponseTemplate::new(200).set_body_json(servers.card("Karn")))
        .mount(&servers.scryfall)
        .await;
    // The line's name matches nothing: Scryfall says so with a 404.
    Mock::given(method("GET"))
        .and(path("/cards/search"))
        .and(query_param("q", r#"(is:showcase) (!"Karn Scion of Urza")"#))
        .respond_with(ResponseTemplate::new(404).set_body_json(json!({ "object": "error" })))
        .expect(1)
        .mount(&servers.scryfall)
        .await;
    // The card it turned out to be is asked about by its set and number.
    Mock::given(method("GET"))
        .and(path("/cards/search"))
        .and(query_param("q", r#"(is:showcase) (set:dom cn:"1")"#))
        .respond_with(search_page(vec![servers.card("Karn")]))
        .expect(1)
        .mount(&servers.scryfall)
        .await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(PNG.to_vec(), "image/png"))
        .mount(&servers.cdn)
        .await;

    let events = run_events(
        &servers.http(),
        RunInput::List {
            text: "Karn Scion of Urza (DOM)\n".into(),
            folder: None,
        },
        &full_card_settings(out.path(), FullCardMode::Always, "is:showcase"),
        Local::default(),
    )
    .await;
    let finals = final_statuses(&events);
    let JobStatus::Done { files, .. } = &finals[0].1 else {
        panic!("{:?}", finals[0])
    };
    assert!(files[0].whole_card);
    assert_eq!(files[0].source, ArtSource::Scryfall);
}

#[tokio::test]
async fn fails_each_card_once_scryfall_rejects_the_full_card_query() {
    let servers = Servers::start().await;
    let out = tempfile::tempdir().unwrap();
    Mock::given(method("POST"))
        .and(path("/cards/collection"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "data": [servers.card("Karn"), servers.card("Agadeem")], "not_found": [],
        })))
        .mount(&servers.scryfall)
        .await;
    // Asked once: the cards after it fail with what Scryfall said.
    Mock::given(method("GET"))
        .and(path("/cards/search"))
        .respond_with(ResponseTemplate::new(400).set_body_json(json!({
            "object": "error", "code": "bad_request", "status": 400,
            "details": "All of your terms were ignored.",
        })))
        .expect(1)
        .mount(&servers.scryfall)
        .await;

    let events = run_events(
        &servers.http(),
        RunInput::List {
            text: "Karn, Scion of Urza (DOM) 1\nAgadeem's Awakening (ZNR) 90\n".into(),
            folder: None,
        },
        &full_card_settings(out.path(), FullCardMode::Always, "frobnicate:yes"),
        Local::default(),
    )
    .await;
    let finals = final_statuses(&events);
    assert_eq!(finals.len(), 2);
    for (_, status) in finals {
        let JobStatus::Failed { error } = status else {
            panic!("{status:?}")
        };
        assert!(
            error.starts_with("Scryfall couldn't check the full-card query: ") && error.contains("ignored"),
            "{error}"
        );
    }
}

#[tokio::test]
async fn looks_up_each_artists_website_once_as_their_art_is_saved() {
    let servers = Servers::start().await;
    let out = tempfile::tempdir().unwrap();
    Mock::given(method("POST"))
        .and(path("/cards/collection"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "data": [servers.card("Karn"), servers.card("Agadeem")], "not_found": [],
        })))
        .mount(&servers.scryfall)
        .await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(JPEG.to_vec(), "image/jpeg"))
        .mount(&servers.cdn)
        .await;
    // Chase Stone's website is in the history; Dmitry Burmak is looked up,
    // once for both of Agadeem's faces.
    Mock::given(method("GET"))
        .and(path("/illustrators"))
        .respond_with(
            ResponseTemplate::new(200).set_body_raw(fixture("illustrators.html"), "text/html; charset=ISO-8859-1"),
        )
        .expect(1)
        .mount(&servers.mtgpics)
        .await;
    Mock::given(method("GET"))
        .and(path("/illus"))
        .and(query_param("art", "841"))
        .respond_with(
            ResponseTemplate::new(200).set_body_raw(fixture("illus_841.html"), "text/html; charset=ISO-8859-1"),
        )
        .expect(1)
        .mount(&servers.mtgpics)
        .await;
    let dir = tempfile::tempdir().unwrap();
    let history = History::open(&dir.path().join("history.sqlite")).unwrap();
    history
        .remember_artist_website("Chase Stone", Some("https://chasestone.example"))
        .unwrap();
    let artists = Artists::default();
    let http = servers.http();
    let input = || RunInput::List {
        text: "Karn, Scion of Urza (DOM) 1\nAgadeem's Awakening (ZNR) 90\n".into(),
        folder: None,
    };
    let scryfall_only = Settings {
        sources: SourceMode::ScryfallOnly,
        ..settings(out.path())
    };

    let events = run_events(
        &http,
        input(),
        &scryfall_only,
        Local {
            history: Some(&history),
            artists: Some(&artists),
            ..Local::default()
        },
    )
    .await;
    let mut websites: Vec<(String, Option<String>)> = events
        .iter()
        .filter_map(|event| match event {
            RunEvent::ArtistWebsite { artist, website } => Some((artist.clone(), website.clone())),
            _ => None,
        })
        .collect();
    websites.sort();
    assert_eq!(
        websites,
        [
            ("Chase Stone".to_owned(), Some("https://chasestone.example".to_owned())),
            ("Dmitry Burmak".to_owned(), None),
        ]
    );

    // Without MTGPics' list of artists, none is looked up.
    let events = run_events(&http, input(), &scryfall_only, Local::default()).await;
    assert!(!events
        .iter()
        .any(|event| matches!(event, RunEvent::ArtistWebsite { .. })));
}

/// A card from the card data fixture, its Scryfall image links pointed at `cdn`.
fn bulk_card(cdn: &str, name: &str) -> Value {
    let jsonl = String::from_utf8(fixture("default_cards.jsonl"))
        .unwrap()
        .replace("https://cards.scryfall.io", cdn);
    jsonl
        .lines()
        .filter(|line| !line.trim().is_empty())
        .map(|line| serde_json::from_str::<Value>(line).unwrap())
        .find(|card| card["name"] == name)
        .unwrap()
}

/// Card data with every card in the fixture, Scryfall's lookups never asked,
/// and every image on the CDN, each sent after `delay`.
async fn tokens_setup(servers: &Servers, dir: &Path, delay: Duration) -> CardData {
    publish_bulk_data(servers, "2026-11-07T10:06:55.230+00:00").await;
    let data = CardData::open(dir.to_owned());
    data.refresh(&servers.http()).await.unwrap();
    for at in ["/cards/collection", "/cards/search", "/cards/named"] {
        Mock::given(path(at))
            .respond_with(ResponseTemplate::new(500))
            .expect(0)
            .mount(&servers.scryfall)
            .await;
    }
    Mock::given(method("GET"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_raw(JPEG.to_vec(), "image/jpeg")
                .set_delay(delay),
        )
        .mount(&servers.cdn)
        .await;
    data
}

/// Runs list `text` from Scryfall with `tokens` as the setting, answering
/// [`RunEvent::TokensFound`] with `answer`; with none, nothing is there to.
async fn run_with_tokens(
    servers: &Servers,
    cards: Option<&CardDb>,
    out: &Path,
    text: &str,
    tokens: TokenImport,
    answer: Option<bool>,
) -> (RunSummary, Vec<RunEvent>) {
    let settings = Settings {
        sources: SourceMode::ScryfallOnly,
        layout_folders: false,
        tokens,
        ..settings(out)
    };
    let (reply, replies) = oneshot::channel();
    let reply = Mutex::new(answer.map(|answer| (reply, answer)));
    let events = Mutex::new(Vec::new());
    let emit = |event: RunEvent| {
        if matches!(event, RunEvent::TokensFound { .. }) {
            if let Some((reply, answer)) = reply.lock().unwrap().take() {
                reply.send(answer).unwrap();
            }
        }
        events.lock().unwrap().push(event);
    };
    let input = RunInput::List {
        text: text.into(),
        folder: None,
    };
    let local = Local {
        cards,
        ..Local::default()
    };
    let replies = answer.map(|_| replies);
    let summary = run(
        &servers.http(),
        input,
        &settings,
        local,
        &CancellationToken::new(),
        replies,
        &emit,
    )
    .await;
    (summary, events.into_inner().unwrap())
}

/// The tokens a run asked about, and the ids and labels of the jobs it added.
fn token_events(events: &[RunEvent]) -> (Option<Vec<String>>, Vec<(u32, String)>) {
    let asked = events.iter().find_map(|event| match event {
        RunEvent::TokensFound { tokens } => Some(tokens.clone()),
        _ => None,
    });
    let added = events
        .iter()
        .filter_map(|event| match event {
            RunEvent::Added { jobs } => Some(jobs.iter().map(|job| (job.id, job.label.clone()))),
            _ => None,
        })
        .flatten()
        .collect();
    (asked, added)
}

#[tokio::test]
async fn adds_the_tokens_and_emblems_a_lists_cards_make() {
    let servers = Servers::start().await;
    let dir = tempfile::tempdir().unwrap();
    let data = tokens_setup(&servers, dir.path(), Duration::ZERO).await;
    let cards = data.current().unwrap();
    let out = tempfile::tempdir().unwrap();

    // Both Karns make the same Construct, and the list has Elspeth's Soldier
    // already.
    let text = "Karn, Scion of Urza (DOM) 1\nElspeth, Knight-Errant (ALA) 9\nKarn, Scion of Urza\nSoldier (TALA) 1";
    let (summary, events) = run_with_tokens(&servers, Some(&cards), out.path(), text, TokenImport::Always, None).await;

    let (asked, added) = token_events(&events);
    assert_eq!(asked, None, "not asked: the setting says always");
    assert_eq!(
        added,
        [
            (5, "Construct (TDOM) 14".to_owned()),
            (6, "Elspeth, Knight-Errant Emblem (TMED) G4".to_owned()),
        ]
    );
    assert_eq!((summary.jobs, summary.done, summary.failed), (6, 6, 0), "{events:?}");
    let saved: Vec<_> = walk(out.path()).iter().map(|file| relative(file, out.path())).collect();
    for token in [
        "scryfall/Construct [TDOM] {14}.jpg",
        "scryfall/Elspeth, Knight-Errant Emblem [TMED] {G4}.jpg",
    ] {
        assert!(saved.contains(&token.to_owned()), "{saved:?}");
    }
    // Each added job is done, under its own id.
    for id in [5, 6] {
        assert!(
            events.iter().any(|event| matches!(
                event,
                RunEvent::Job { id: done, status: JobStatus::Done { .. } } if *done == id
            )),
            "job {id}: {events:?}"
        );
    }
}

#[tokio::test]
async fn asks_about_tokens_before_the_downloads_are_done() {
    let servers = Servers::start().await;
    let dir = tempfile::tempdir().unwrap();
    // Slow downloads: the first few take a while, and the rest wait their turn.
    let data = tokens_setup(&servers, dir.path(), Duration::from_millis(300)).await;
    let cards = data.current().unwrap();
    let out = tempfile::tempdir().unwrap();

    // More cards than are downloaded at once, the one that makes a token last
    // and named without a set, so it's looked up rather than known from the start.
    let text = "Lightning Bolt (LEA) 161\nDemonic Tutor (CMM) 150\nBlightsteel Colossus (MBS) 99\n\
                Agadeem's Awakening (ZNR) 90\nDemonic Tutor (CMM) 509\nKarn, Scion of Urza";
    let (summary, events) =
        run_with_tokens(&servers, Some(&cards), out.path(), text, TokenImport::Ask, Some(true)).await;

    let asked = events
        .iter()
        .position(|event| matches!(event, RunEvent::TokensFound { .. }))
        .expect("asked about tokens");
    let first_done = events
        .iter()
        .position(|event| {
            matches!(
                event,
                RunEvent::Job {
                    status: JobStatus::Done { .. },
                    ..
                }
            )
        })
        .unwrap();
    assert!(asked < first_done, "asked only after a job was done: {events:?}");
    assert_eq!(token_events(&events).1, [(7, "Construct (TDOM) 14".to_owned())]);
    assert_eq!((summary.jobs, summary.done), (7, 7), "{events:?}");
}

#[tokio::test]
async fn adds_tokens_only_when_the_user_says_to() {
    let servers = Servers::start().await;
    let dir = tempfile::tempdir().unwrap();
    let data = tokens_setup(&servers, dir.path(), Duration::ZERO).await;
    let cards = data.current().unwrap();
    let construct = vec!["Construct (TDOM) 14".to_owned()];

    for (tokens, answer, asked, jobs) in [
        (TokenImport::Ask, Some(true), Some(construct.clone()), 2),
        (TokenImport::Ask, Some(false), Some(construct.clone()), 1),
        // No one to ask: they aren't looked for.
        (TokenImport::Ask, None, None, 1),
        (TokenImport::Never, Some(true), None, 1),
    ] {
        let out = tempfile::tempdir().unwrap();
        let (summary, events) = run_with_tokens(
            &servers,
            Some(&cards),
            out.path(),
            "Karn, Scion of Urza (DOM) 1",
            tokens,
            answer,
        )
        .await;
        let case = format!("{tokens:?}, answered {answer:?}");
        let (was_asked, added) = token_events(&events);
        assert_eq!(was_asked, asked, "{case}");
        assert_eq!(added.len(), jobs - 1, "{case}");
        assert_eq!((summary.jobs, summary.done), (jobs as u32, jobs as u32), "{case}");
        assert!(matches!(events.last(), Some(RunEvent::Finished { .. })), "{case}");
    }
}

#[tokio::test]
async fn asks_scryfall_for_tokens_the_card_data_lacks() {
    let servers = Servers::start().await;
    let out = tempfile::tempdir().unwrap();
    Mock::given(method("POST"))
        .and(path("/cards/collection"))
        .and(body_partial_json(json!({ "identifiers": [
            { "set": "dom", "collector_number": "1" },
        ]})))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "data": [servers.card("Karn")],
            "not_found": [],
        })))
        .expect(1)
        .mount(&servers.scryfall)
        .await;
    Mock::given(method("POST"))
        .and(path("/cards/collection"))
        .and(body_partial_json(json!({ "identifiers": [
            { "id": "c5eafa38-5333-4ef2-9661-08074c580a32" },
        ]})))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "data": [bulk_card(&servers.cdn.uri(), "Construct")],
            "not_found": [],
        })))
        .expect(1)
        .mount(&servers.scryfall)
        .await;
    Mock::given(method("GET"))
        .respond_with(ResponseTemplate::new(200).set_body_raw(JPEG.to_vec(), "image/jpeg"))
        .mount(&servers.cdn)
        .await;

    let (summary, events) = run_with_tokens(
        &servers,
        None,
        out.path(),
        "Karn, Scion of Urza (DOM) 1",
        TokenImport::Ask,
        Some(true),
    )
    .await;
    let (asked, added) = token_events(&events);
    assert_eq!(asked, Some(vec!["Construct (TDOM) 14".to_owned()]));
    assert_eq!(added, [(2, "Construct (TDOM) 14".to_owned())]);
    assert_eq!((summary.jobs, summary.done), (2, 2), "{events:?}");
}

/// What of a board's rows the lookup decides: each one's face, by name.
fn board_faces(board: &Board) -> Vec<(&str, Option<&str>)> {
    board
        .rows
        .iter()
        .map(|row| (row.name.as_str(), row.face.as_ref().map(|face| face.name.as_str())))
        .collect()
}

#[tokio::test]
async fn builds_a_themed_board_from_the_card_data() {
    let servers = Servers::start().await;
    let dir = tempfile::tempdir().unwrap();
    let data = tokens_setup(&servers, dir.path(), Duration::ZERO).await;
    let list = wishlist::read(
        "Card Name\tSet\tNickname\n\
         Lightning Bolt\tLEA\tDin's Fire\n\
         Agadeem's Awakening\t\tShadow Temple // Bottom of the Well\n",
    )
    .unwrap();
    let cards = data.current();
    let board = board::build(&servers.http(), cards.as_deref(), &Settings::default(), list)
        .await
        .unwrap();
    assert_eq!(
        board_faces(&board),
        [
            ("Lightning Bolt", Some("Lightning Bolt")),
            ("Agadeem's Awakening", Some("Agadeem's Awakening")),
            ("Agadeem's Awakening", Some("Agadeem, the Undercrypt")),
        ]
    );
    assert_eq!(board.rows[0].face.as_ref().unwrap().set, "LEA");
    assert_eq!(board.rows[2].nickname, "Bottom of the Well");
}

#[tokio::test]
async fn asks_scryfall_for_a_themed_boards_other_cards_and_keeps_unknown_ones() {
    let servers = Servers::start().await;
    // All in one request, by name.
    Mock::given(method("POST"))
        .and(path("/cards/collection"))
        .and(body_partial_json(json!({ "identifiers": [
            { "name": "Karn, Scion of Urza" }, { "name": "Bonecrusher Gaint" }, { "name": "Nobody" },
        ] })))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({
            "data": [servers.card("Karn")],
            "not_found": [{ "name": "Bonecrusher Gaint" }, { "name": "Nobody" }],
        })))
        .expect(1)
        .mount(&servers.scryfall)
        .await;
    Mock::given(method("GET"))
        .and(path("/cards/named"))
        .and(query_param("fuzzy", "Bonecrusher Gaint"))
        .respond_with(ResponseTemplate::new(200).set_body_json(servers.card("Bonecrusher")))
        .mount(&servers.scryfall)
        .await;
    Mock::given(method("GET"))
        .and(path("/cards/named"))
        .and(query_param("fuzzy", "Nobody"))
        .respond_with(ResponseTemplate::new(404).set_body_json(json!({ "object": "error" })))
        .mount(&servers.scryfall)
        .await;
    let list = wishlist::read("Karn, Scion of Urza\nBonecrusher Gaint\nNobody\n").unwrap();
    let board = board::build(&servers.http(), None, &Settings::default(), list)
        .await
        .unwrap();
    assert_eq!(
        board_faces(&board),
        [
            ("Karn, Scion of Urza", Some("Karn, Scion of Urza")),
            ("Bonecrusher Gaint", Some("Bonecrusher Giant")),
            ("Nobody", None),
        ]
    );
}

/// Every card would look like one that doesn't exist, for good.
#[tokio::test]
async fn starts_no_themed_board_while_scryfall_cant_be_asked() {
    let servers = Servers::start().await;
    Mock::given(path("/cards/collection"))
        .respond_with(ResponseTemplate::new(403))
        .mount(&servers.scryfall)
        .await;
    Mock::given(path("/cards/named"))
        .respond_with(ResponseTemplate::new(403))
        .mount(&servers.scryfall)
        .await;
    let list = wishlist::read("Sol Ring\n").unwrap();
    let error = board::build(&servers.http(), None, &Settings::default(), list)
        .await
        .unwrap_err();
    assert!(error.to_string().contains("403"), "{error}");
}

/// A card named wrongly in the list gets its card, and a row for each face, with
/// the rows that were there where they were.
#[tokio::test]
async fn corrects_a_themed_boards_card() {
    let servers = Servers::start().await;
    let dir = tempfile::tempdir().unwrap();
    let data = tokens_setup(&servers, dir.path(), Duration::ZERO).await;
    let cards = data.current();
    let (http, settings) = (servers.http(), Settings::default());
    Mock::given(path("/cards/collection"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "data": [], "not_found": [] })))
        .with_priority(1)
        .mount(&servers.scryfall)
        .await;
    Mock::given(path("/cards/named"))
        .respond_with(ResponseTemplate::new(404))
        .with_priority(1)
        .mount(&servers.scryfall)
        .await;
    let list = wishlist::read(
        "Card Name\tQty\tNickname\n\
         Agadeem\t2\tShadow Temple // Bottom of the Well\n\
         Lightning Bolt\t1\tDin's Fire\n",
    )
    .unwrap();
    let mut board = board::build(&http, cards.as_deref(), &settings, list).await.unwrap();
    assert_eq!(board.rows[0].face, None);

    let find = |line: &'static str| board::find_card(&http, cards.as_deref(), &settings, line);
    assert!(find("Agadeem").await.unwrap().is_none());
    assert!(find("  ").await.unwrap().is_none());
    let card = find("Agadeem's Awakening").await.unwrap().unwrap();
    board.correct_card(0, &card).unwrap();
    assert_eq!(
        board_faces(&board),
        [
            (
                "Agadeem's Awakening // Agadeem, the Undercrypt",
                Some("Agadeem's Awakening")
            ),
            ("Lightning Bolt", Some("Lightning Bolt")),
            (
                "Agadeem's Awakening // Agadeem, the Undercrypt",
                Some("Agadeem, the Undercrypt")
            ),
        ]
    );
    let nicknames: Vec<&str> = board.rows.iter().map(|row| row.nickname.as_str()).collect();
    assert_eq!(nicknames, ["Shadow Temple", "Din's Fire", "Bottom of the Well"]);
    assert_eq!((board.rows[2].quantity, board.rows[2].card), (2, 0));
    // It has its card now.
    assert!(board.correct_card(0, &card).is_err());
    assert!(board.correct_card(9, &card).is_err());
}

/// A row looking for each of `wishes`.
fn wanting_row(wishes: &[&str]) -> BoardRow {
    serde_json::from_value(json!({
        "card": 0, "name": "Sol Ring", "quantity": 1, "face": null, "nickname": "", "from": "",
        "idea": "decided", "wishes": wishes, "notes": "", "link": "", "artist": "", "pick": null,
    }))
    .unwrap()
}

/// A picture unlike that of any other `seed`, as a PNG.
fn picture(seed: u32) -> Vec<u8> {
    let mut png = std::io::Cursor::new(Vec::new());
    image::RgbImage::from_fn(90, 64, |x, y| {
        let patch = x / 10 * 7 + y / 8 * 13 + seed;
        image::Rgb([(patch.wrapping_mul(2_654_435_761) >> 24) as u8; 3])
    })
    .write_to(&mut png, image::ImageFormat::Png)
    .unwrap();
    png.into_inner()
}

async fn answer(server: &MockServer, at: &str, body: impl Into<Vec<u8>>) {
    Mock::given(path(at))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(body))
        .mount(server)
        .await;
}

fn seen(found: &[Candidate]) -> Vec<(FoundSite, String)> {
    found.iter().map(|art| (art.site, FoundArt::from(art).title)).collect()
}

#[tokio::test]
async fn finds_themed_art_on_every_site_that_answers() {
    let servers = Servers::start().await;
    let cdn = &servers.cdn;
    let at = |path: &str| format!("{}{path}", cdn.uri());
    for seed in 1..=5 {
        answer(cdn, &format!("/small/{seed}"), picture(seed)).await;
    }
    let post = |id: u32, tags: &str, extra: Value| {
        let mut post = json!({
            "id": id, "created_at": "2019-02-03T04:05:06", "score": 5, "source": "", "pixiv_id": null,
            "md5": format!("md5-{id}"), "file_url": at(&format!("/full/{id}")), "file_ext": "png",
            "image_width": 2512, "image_height": 1839, "tag_string": tags,
            "tag_string_artist": "jane_doe_(artist)", "tag_string_character": tags,
            "tag_string_copyright": "the_legend_of_zelda",
            "media_asset": { "variants": [{ "type": "360x360", "url": at(&format!("/small/{id}")) }] },
        });
        post.as_object_mut().unwrap().extend(extra.as_object().unwrap().clone());
        post
    };
    // By tag it finds too few, so it's asked by what the artist called it too.
    Mock::given(path("/danbooru/posts.json"))
        .and(query_param("tags", "*triforce* *zelda* rating:g"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([
            post(1, "triforce", json!({ "source": "https://x.com/jane/status/7" })),
            post(9, "triforce comic", json!({})),
            post(9, "triforce chibi_link", json!({ "tag_string": "triforce fan_game" })),
            // Hidden at the artist's request.
            { "image_width": 1, "image_height": 1, "score": 0 },
        ])))
        .expect(1)
        .mount(cdn)
        .await;
    Mock::given(path("/danbooru/posts.json"))
        .and(query_param("tags", "commentary:\"Triforce\" *zelda* rating:g"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([post(2, "relief", json!({}))])))
        .expect(1)
        .mount(cdn)
        .await;
    // The first again, larger, and one that isn't of the theme.
    let safebooru = |id: u32, tags: &str, hash: &str| {
        json!({
            "id": id, "created_at": "Wed Dec 30 05:30:14 +0100 2020", "score": null, "width": 5024, "height": 3678,
            "hash": hash, "image": "a.jpg", "source": "", "tags": tags,
            "file_url": at("/full/safe"), "preview_url": at("/small/3"), "sample_url": "",
        })
    };
    answer(
        cdn,
        "/safebooru/index.php",
        json!([
            safebooru(1, "triforce the_legend_of_zelda", "md5-1"),
            safebooru(2, "triforce_heights", "x")
        ])
        .to_string(),
    )
    .await;
    // It says it's been asked too much, and isn't asked again.
    let wallhaven = MockServer::start().await;
    Mock::given(path("/api/v1/search"))
        .respond_with(ResponseTemplate::new(429))
        .expect(1)
        .mount(&wallhaven)
        .await;
    answer(cdn, "/deviantart/rss.xml", "<rss></rss>").await;
    // It doesn't rate what's posted.
    Mock::given(path("/bluesky/xrpc/app.bsky.feed.searchPosts"))
        .respond_with(ResponseTemplate::new(200).set_body_string("{}"))
        .expect(0)
        .mount(cdn)
        .await;
    // The wiki's API is where its second try is.
    Mock::given(path("/api.php"))
        .and(query_param("meta", "siteinfo"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "query": { "general": {} } })))
        .expect(1)
        .mount(cdn)
        .await;
    let file = |title: &str, index: u32, small: &str, category: &str| {
        json!({
            "title": format!("File:{title}.png"), "index": index,
            "imageinfo": [{
                "width": 1600, "height": 1400, "url": at(&format!("/full/{index}.png")), "thumburl": at(small),
                "descriptionurl": at("/wiki/File"), "mime": "image/png",
            }],
            "categories": [{ "title": format!("Category:{category}") }],
        })
    };
    Mock::given(path("/api.php"))
        .and(query_param("generator", "search"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "query": { "pages": [
            file("TWW Triforce", 2, "/small/5", "Screenshots"),
            file("ALttP Triforce", 1, "/small/4", "Zelda Artwork"),
            file("Triforce Sprite", 3, "/small/3", "Sprites"),
            file("Ganon", 4, "/small/3", "Zelda Artwork"),
        ] } })))
        .mount(cdn)
        .await;

    let dir = tempfile::tempdir().unwrap();
    let theme = Theme {
        search: "zelda".into(),
        leave_out: "fan game".into(),
        wikis: format!("{}/wiki/Main_Page", cdn.uri()),
        ..Theme::default()
    };
    let http = servers.http_with(|config| config.endpoints.wallhaven = wallhaven.uri());
    let finder = Finder::new(&http, theme, None, dir.path());
    // The other has been seen to since.
    let row = |at| (at == 3).then(|| wanting_row(&["Triforce"]));
    let results = std::sync::Mutex::new(Vec::new());
    finder
        .find_all(vec![3, 4], &CancellationToken::new(), &row, &|row, art| {
            results.lock().unwrap().push((row, art));
        })
        .await;
    let results = results.into_inner().unwrap();
    let [(4, None), (3, Some(found))] = results.as_slice() else {
        panic!("{results:?}")
    };
    assert_eq!(
        seen(found),
        [
            (FoundSite::Wiki, "ALttP Triforce".to_owned()),
            // The larger copy, with the smaller one's credit.
            (FoundSite::Safebooru, "triforce".to_owned()),
            (FoundSite::Wiki, "TWW Triforce".to_owned()),
            (FoundSite::Danbooru, "relief".to_owned()),
        ]
    );
    let first = FoundArt::from(&found[1]);
    assert_eq!((first.artist.as_str(), first.year), ("jane doe", Some(2019)));
    assert_eq!(found[1].page.as_deref(), Some("https://x.com/jane/status/7"));
    assert_eq!(first.print.unwrap().dpi, 2400);
    assert!(FoundArt::from(&found[0]).official);
    // A small picture for each that's shown, and nothing else left behind.
    let files = || std::fs::read_dir(dir.path()).unwrap().count();
    assert!(found
        .iter()
        .all(|art| std::path::Path::new(&FoundArt::from(art).path).exists()));
    assert_eq!(files(), found.len());

    // Looking for the next, Wallhaven is left alone.
    finder.find(&wanting_row(&["Triforce"]), Some("Triforce heights")).await;
    let trouble = finder.trouble();
    assert_eq!(trouble.len(), 1, "{trouble:?}");
    assert_eq!(
        (trouble[0].site.as_str(), trouble[0].message.as_str()),
        ("Wallhaven", "it's been asked too much for now")
    );
    // They go with what they're of.
    drop(results);
    assert_eq!(files(), 0);
}

/// What isn't safe for work is only looked for when it's allowed, and what
/// sexualises the young never is shown.
#[tokio::test]
async fn finds_what_isnt_safe_for_work_only_if_allowed() {
    let servers = Servers::start().await;
    let cdn = &servers.cdn;
    let at = |path: &str| format!("{}{path}", cdn.uri());
    for seed in 1..=10 {
        answer(cdn, &format!("/small/{seed}"), picture(seed)).await;
    }
    // The next few look too much like one of those.
    answer(cdn, "/small/11", picture(51)).await;
    let post = |id: u32, rating: &str, tags: &str| {
        json!({
            "id": id, "rating": rating, "score": 100 - id, "file_url": at(&format!("/full/{id}")), "file_ext": "png",
            "image_width": 2512, "image_height": 1839, "tag_string": format!("triforce zelda {tags}"),
            "media_asset": { "variants": [{ "type": "360x360", "url": at(&format!("/small/{id}")) }] },
        })
    };
    let asked = |site: &str, name: &'static str, value: &'static str, body: Value| {
        Mock::given(path(site.to_owned()))
            .and(query_param(name, value))
            .respond_with(ResponseTemplate::new(200).set_body_json(body))
            .mount(cdn)
    };
    let safe = json!([post(1, "g", "relief"), post(2, "g", "swimsuit")]);
    asked("/danbooru/posts.json", "tags", "*triforce* *zelda* rating:g", safe).await;
    let wide = "*triforce* *zelda* rating:g ratio:1.17..2.05";
    asked("/danbooru/posts.json", "tags", wide, json!([post(6, "g", "relief")])).await;
    answer(cdn, "/danbooru/posts.json", "[]").await;
    let all = json!([
        post(1, "g", "relief"),
        post(2, "s", "swimsuit"),
        post(3, "e", "loli"),
        post(4, "q", "child"),
        post(8, "g", "child swimsuit"),
    ]);
    asked("/danbooru-nsfw/posts.json", "tags", "*triforce* *zelda*", all).await;
    answer(cdn, "/danbooru-nsfw/posts.json", "[]").await;
    let wallpaper = |id: u32| {
        json!({ "data": [{
            "url": "https://wallhaven.cc/w/a", "dimension_x": 3000, "dimension_y": 2000,
            "path": at(&format!("/full/{id}")), "thumbs": { "original": at(&format!("/small/{id}")) },
        }] })
    };
    for (purity, id, without) in [
        ("100", 5, "Triforce zelda -loli -shota"),
        (
            "110",
            6,
            "Triforce zelda -loli -shota -child -children -young -kid -teen -baby",
        ),
    ] {
        Mock::given(path("/wallhaven/api/v1/search"))
            .and(query_param("purity", purity))
            .and(query_param("q", without))
            .respond_with(ResponseTemplate::new(200).set_body_json(wallpaper(id)))
            .mount(cdn)
            .await;
    }
    let safebooru = "/safebooru/index.php";
    let other = |id: u32, tags: &str| {
        json!({
            "id": id, "rating": "questionable", "width": 5024, "height": 3678, "image": "a.jpg", "tags": tags,
            "file_url": at(&format!("/full/{id}")), "preview_url": at(&format!("/small/{id}")),
        })
    };
    asked(
        safebooru,
        "tags",
        "triforce* rating:general sort:score:desc -ai-generated",
        json!([]),
    )
    .await;
    asked(
        safebooru,
        "tags",
        "triforce* sort:score:desc -ai-generated",
        json!([other(10, "triforce zelda kids"), other(11, "triforce zelda")]),
    )
    .await;
    // The first again by its looks alone; one that doesn't name it; one said to be
    // nude; and one whose poster doesn't want visitors to see it.
    let sky = |id: u32, small: u32, text: &str, label: Option<&str>| {
        let labels: Vec<Value> = label.iter().map(|val| json!({ "val": val })).collect();
        json!({
            "uri": format!("at://a/b/{id}"), "author": { "handle": "joan.example" }, "record": { "text": text },
            "embed": { "images": [{ "thumb": at(&format!("/small/{small}")), "fullsize": at(&format!("/full/{id}")) }] },
            "labels": labels,
        })
    };
    Mock::given(path("/bluesky/xrpc/app.bsky.feed.searchPosts"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "posts": [
            sky(20, 1, "Triforce", None),
            sky(21, 8, "Good morning", None),
            sky(7, 7, "Triforce", Some("nudity")),
            sky(8, 8, "Triforce", Some("!no-unauthenticated")),
            sky(22, 8, "The Triforce #YoungLink", Some("nudity")),
            sky(23, 8, "Triforce #ロリ", None),
            sky(24, 8, "Triforce lolicon", None),
            sky(9, 9, "Triforce グロリア", None),
            { "uri": "at://x/y/d", "author": { "handle": "jo.example" }, "record": { "text": "No picture: Triforce" } },
        ] })))
        // Once for each wish, and for the best and the newest as more, when it's allowed.
        .expect(4)
        .mount(cdn)
        .await;
    let web = |id: u32, title: &str| {
        json!({
            "title": title, "url": "https://jane.example/", "thumbnail": { "src": at(&format!("/small/{id}")) },
            "properties": { "url": at(&format!("/full/{id}")) },
        })
    };
    let brave = "/brave/res/v1/images/search";
    asked(
        brave,
        "safesearch",
        "strict",
        json!({ "results": [web(1, "Nayru as a child")] }),
    )
    .await;
    asked(
        brave,
        "safesearch",
        "off",
        json!({ "results": [web(2, "Nayru"), web(3, "Nayru as a child")] }),
    )
    .await;

    let dir = tempfile::tempdir().unwrap();
    let http = servers.http();
    let theme = Theme {
        search: "zelda".into(),
        wikis: at("/nowhere"),
        ..Theme::default()
    };
    let row = wanting_row(&["Triforce"]);
    let images = |found: &[Candidate]| {
        let mut images: Vec<u32> = found
            .iter()
            .map(|art| art.image.rsplit('/').next().unwrap().parse().unwrap())
            .collect();
        images.sort_unstable();
        images
    };
    let finder = |theme: &Theme, key| Finder::new(&http, theme.clone(), key, dir.path());
    let found = finder(&theme, None).find(&row, None).await;
    assert_eq!(images(&found), [1, 5]);
    assert!(found.iter().all(|art| !FoundArt::from(art).nsfw));
    let found = finder(&theme, None).allowing_nsfw(true).find(&row, None).await;
    assert_eq!(images(&found), [1, 2, 6, 7, 9, 11]);
    assert!(found.iter().all(|art| FoundArt::from(art).nsfw));

    // What's left of one search is no use to the other.
    let mut rest = find::Rest::default();
    let more = finder(&theme, None).find_more(&row, "Triforce", &[], &mut rest).await;
    assert_eq!(images(&more), [1, 5]);
    let more = finder(&theme, None)
        .allowing_nsfw(true)
        .find_more(&row, "Triforce", &[], &mut rest)
        .await;
    assert_eq!(images(&more), [1, 2, 6, 7, 9, 11]);

    // A shape is asked for as well as the rating.
    let wide = Theme {
        shape: Some(ArtShape::Wide),
        ..theme.clone()
    };
    let found = finder(&wide, None).find(&row, None).await;
    assert_eq!(images(&found), [5, 6]);

    // The web is only asked for what the others don't have.
    let row = wanting_row(&["Nayru"]);
    let find = |nsfw| {
        let finder = finder(&theme, Some("key")).allowing_nsfw(nsfw);
        let row = &row;
        async move { finder.find(row, None).await }
    };
    assert_eq!(images(&find(false).await)[..], [1]);
    assert_eq!(images(&find(true).await)[..], [2]);
}

#[tokio::test]
async fn searches_the_web_only_for_what_no_other_site_has() {
    let servers = Servers::start().await;
    let cdn = &servers.cdn;
    let at = |path: &str| format!("{}{path}", cdn.uri());
    answer(cdn, "/danbooru/posts.json", "[]").await;
    answer(cdn, "/bluesky/xrpc/app.bsky.feed.searchPosts", "{}").await;
    answer(cdn, "/deviantart/rss.xml", "").await;
    Mock::given(path("/wallhaven/api/v1/search"))
        .and(query_param_contains("q", "Triforce"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "data": [{
            "url": "https://wallhaven.cc/w/a", "source": "", "dimension_x": 3840, "dimension_y": 2160,
            "created_at": "2016-01-01 00:00:00", "path": at("/full"), "thumbs": { "original": at("/small/1") },
        }] })))
        .mount(cdn)
        .await;
    answer(cdn, "/small/1", picture(1)).await;
    answer(cdn, "/small/2", picture(2)).await;
    Mock::given(path("/brave/res/v1/images/search"))
        .and(header("X-Subscription-Token", "the-key"))
        .and(query_param("q", "Tingle Tuner zelda art"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "results": [
            {
                "title": "Tingle Tuner", "url": "https://jane.example/tuner",
                "thumbnail": { "src": at("/small/2") }, "properties": { "url": at("/full/web") },
            },
            { "title": "AI art of it", "url": "https://x.example", "thumbnail": { "src": at("/small/1") },
              "properties": { "url": at("/full/other") } },
            { "title": "No picture" },
        ] })))
        .expect(1)
        .mount(cdn)
        .await;
    // Where it's from has to be said.
    Mock::given(path("/full/web"))
        .and(header("Referer", "https://jane.example/tuner"))
        .respond_with(ResponseTemplate::new(200).set_body_bytes(PNG))
        .expect(1)
        .mount(cdn)
        .await;

    let dir = tempfile::tempdir().unwrap();
    let http = servers.http();
    let theme = Theme {
        search: "zelda".into(),
        // No wiki answers here.
        wikis: at("/nowhere"),
        ..Theme::default()
    };
    let finder = Finder::new(&http, theme.clone(), Some(" the-key "), dir.path());
    let found = finder.find(&wanting_row(&["Triforce"]), None).await;
    assert_eq!(seen(&found), [(FoundSite::Wallhaven, String::new())]);

    let found = finder.find(&wanting_row(&["Tingle Tuner"]), None).await;
    assert_eq!(seen(&found), [(FoundSite::Web, "Tingle Tuner".to_owned())]);
    // Looked at and picked at once, it's downloaded once.
    let picked = found[0].clone();
    let (file, again) = tokio::join!(
        find::download(&http, &found[0], dir.path()),
        find::download(&http, &picked, dir.path())
    );
    let (file, again) = (file.unwrap(), again.unwrap());
    assert_eq!(std::fs::read(file.path()).unwrap(), PNG);
    assert_eq!(file.path().extension().unwrap(), "png");
    // The site hadn't said.
    assert!(FoundArt::from(&found[0]).size.is_none() && FullArt::from(&*file).path.ends_with(".png"));
    assert_eq!(again.path(), file.path());
    let path = file.path().to_owned();
    drop((again, picked, found));
    assert!(path.exists());
    drop(file);
    assert!(!path.exists());
    let troubles = finder.trouble();
    assert_eq!(troubles.len(), 1);
    assert_eq!(
        (troubles[0].site.as_str(), troubles[0].message.as_str()),
        (at("/nowhere").as_str(), "it couldn't be read as a wiki")
    );

    // Without a key there's no asking.
    let finder = Finder::new(&http, theme, Some(" "), dir.path());
    assert!(finder.find(&wanting_row(&["Tingle Tuner"]), None).await.is_empty());
}

/// A thing or a place is looked for with nobody in the picture first.
#[tokio::test]
async fn looks_for_a_thing_on_its_own() {
    let servers = Servers::start().await;
    let cdn = &servers.cdn;
    let at = |path: &str| format!("{}{path}", cdn.uri());
    for seed in 1..=7 {
        answer(cdn, &format!("/small/{seed}"), picture(seed)).await;
    }
    let post = |id: u32, tags: &str| {
        json!({
            "id": id, "score": 5, "md5": format!("md5-{id}"), "file_url": at(&format!("/full/{id}")), "file_ext": "png",
            "image_width": 2512, "image_height": 1839, "tag_string": tags, "tag_string_character": "",
            "media_asset": { "variants": [{ "type": "360x360", "url": at(&format!("/small/{id}")) }] },
        })
    };
    let danbooru = |tags: &'static str, posts: Value, times: u64| {
        Mock::given(path("/danbooru/posts.json"))
            .and(query_param("tags", tags))
            .respond_with(ResponseTemplate::new(200).set_body_json(posts))
            .expect(times)
            .mount(cdn)
    };
    let alone: Vec<Value> = (1..=6)
        .map(|id| post(id, "master_sword no_humans the_legend_of_zelda"))
        .chain([
            post(7, "master_sword no_humans another_game"),
            post(7, "master_sword no_humans zelda fan_game"),
        ])
        .collect();
    danbooru("*master_sword* no_humans rating:g", json!(alone), 1).await;
    danbooru(
        "*master_sword* *zelda* rating:g",
        json!([post(7, "master_sword link zelda")]),
        1,
    )
    .await;
    danbooru(
        "*hyrule_castle* no_humans rating:g",
        // The rest are left out, and don't count.
        json!((2..=9)
            .map(|id| post(id, "hyrule_castle no_humans zelda fan_game"))
            .chain([post(1, "hyrule_castle no_humans zelda")])
            .collect::<Vec<_>>()),
        1,
    )
    .await;
    danbooru(
        "*hyrule_castle* *zelda* rating:g",
        json!([1, 2, 3, 4].map(|id| post(id, "hyrule_castle zelda"))),
        1,
    )
    .await;

    let dir = tempfile::tempdir().unwrap();
    let http = servers.http();
    let theme = Theme {
        search: "zelda".into(),
        leave_out: "fan game".into(),
        // Or it would be Fandom's, for real.
        wikis: at("/nowhere"),
        ..Theme::default()
    };
    let finder = Finder::new(&http, theme, None, dir.path());
    let row = |wish: &str, kind: Value| {
        let mut row = wanting_row(&[]);
        row.wishes = serde_json::from_value(json!([{ "name": wish, "kind": kind }])).unwrap();
        row
    };
    // Six of the sword alone are enough, and the other game's isn't one.
    let found = finder.find(&row("Master Sword", json!("item")), None).await;
    assert_eq!(found.len(), 6);
    // Nobody has said it's a thing.
    let found = finder
        .find(&row("Master Sword", Value::Null), Some("Master Sword"))
        .await;
    assert_eq!(found.len(), 1);
    // One castle isn't enough, so those with someone in front come after it.
    let found = finder.find(&row("Hyrule Castle", json!("location")), None).await;
    assert_eq!(found.len(), 4);
    assert!(found[0].image.ends_with("/full/1"));

    // One way of asking that fails doesn't lose what the other gives.
    Mock::given(path("/safebooru/index.php"))
        .and(query_param_contains("tags", "no_humans"))
        .respond_with(ResponseTemplate::new(500))
        .mount(cdn)
        .await;
    Mock::given(path("/safebooru/index.php"))
        .and(query_param_contains("tags", "triforce* rating"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!([{
            "id": 1, "width": 2512, "height": 1839, "image": "a.jpg", "tags": "triforce zelda",
            "file_url": at("/full/5"), "preview_url": at("/small/5"),
        }])))
        .mount(cdn)
        .await;
    let found = finder.find(&row("Triforce", json!("item")), None).await;
    assert_eq!(seen(&found), [(FoundSite::Safebooru, String::new())]);
}

/// More is each site's next best, then its next page, then what the web has: until
/// there's nothing left to ask for.
#[tokio::test]
async fn finds_more_themed_art() {
    let servers = Servers::start().await;
    let cdn = &servers.cdn;
    let at = |path: &str| format!("{}{path}", cdn.uri());
    for seed in 1..=10 {
        answer(cdn, &format!("/small/{seed}"), picture(seed)).await;
    }
    // The next few look too much like one of those.
    answer(cdn, "/small/11", picture(51)).await;
    let danbooru = |page: &'static str, ids: std::ops::RangeInclusive<u32>, times: u64| {
        let posts: Vec<Value> = ids
            .map(|id| {
                json!({
                    "id": id, "score": 100 - id, "md5": format!("md5-{id}"), "file_url": at(&format!("/full/{id}")),
                    "file_ext": "png", "image_width": 2512, "image_height": 1839, "tag_string": "triforce zelda",
                    "media_asset": { "variants": [{ "type": "360x360", "url": at(&format!("/small/{id}")) }] },
                })
            })
            .collect();
        Mock::given(path("/danbooru-nsfw/posts.json"))
            .and(query_param("tags", "*triforce* *zelda*"))
            .and(query_param("page", page))
            .respond_with(ResponseTemplate::new(200).set_body_json(posts))
            .expect(times)
            .mount(cdn)
    };
    danbooru("1", 1..=8, 2).await;
    danbooru("2", 9..=9, 1).await;
    #[allow(clippy::reversed_empty_ranges)]
    for page in ["3", "4", "5"] {
        danbooru(page, 1..=0, 1).await;
    }
    answer(cdn, "/danbooru-nsfw/posts.json", "[]").await;
    answer(cdn, "/deviantart/rss.xml", "").await;
    // The newest are its second page.
    Mock::given(path("/bluesky/xrpc/app.bsky.feed.searchPosts"))
        .and(query_param("sort", "latest"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "posts": [{
            "uri": "at://a/b/c", "author": { "handle": "joan.example" }, "record": { "text": "Triforce" },
            "embed": { "images": [{ "thumb": at("/small/10"), "fullsize": at("/full/10") }] },
        }] })))
        .expect(1)
        .mount(cdn)
        .await;
    answer(cdn, "/bluesky/xrpc/app.bsky.feed.searchPosts", "{}").await;
    Mock::given(path("/brave/res/v1/images/search"))
        .and(query_param("count", "200"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "results": [{
            "title": "Triforce", "url": "https://jane.example/", "thumbnail": { "src": at("/small/11") },
            "properties": { "url": at("/full/11") },
        }] })))
        .expect(1)
        .mount(cdn)
        .await;

    let dir = tempfile::tempdir().unwrap();
    let http = servers.http();
    let theme = Theme {
        search: "zelda".into(),
        wikis: at("/nowhere"),
        ..Theme::default()
    };
    let finder = Finder::new(&http, theme, Some("key"), dir.path()).allowing_nsfw(true);
    let row = wanting_row(&["Triforce"]);
    let names = |found: &[Candidate]| {
        let name = |art: &Candidate| art.image.rsplit('/').next().unwrap().to_owned();
        found.iter().map(name).collect::<Vec<_>>()
    };
    let mut shown = finder.find(&row, Some("Triforce")).await;
    assert_eq!(names(&shown), ["1", "2", "3", "4", "5", "6"]);
    let mut rest = find::Rest::default();
    for expected in [&["7", "10", "8", "9"][..], &["11"], &[]] {
        let more = finder.find_more(&row, "triforce ", &shown, &mut rest).await;
        assert_eq!(names(&more), expected);
        find::add(&mut shown, more);
        assert_eq!(rest.has_ended(), expected.is_empty());
    }
    assert_eq!(names(&shown), ["1", "2", "3", "4", "5", "6", "7", "10", "8", "9", "11"]);
}

/// What another site has shown since takes no place among a site's next, and a wiki
/// that couldn't be asked is asked again.
#[tokio::test]
async fn finds_more_past_what_two_sites_share() {
    let servers = Servers::start().await;
    let cdn = &servers.cdn;
    let at = |path: &str| format!("{}{path}", cdn.uri());
    for seed in 1..=20_u64 {
        let mut png = std::io::Cursor::new(Vec::new());
        image::RgbImage::from_fn(90, 64, |x, y| {
            let patch = u64::from(x / 10 + y / 8 * 9) + seed * 1000;
            // Mixed well enough that no two look alike.
            let mixed = patch.wrapping_mul(0x9e37_79b9_7f4a_7c15);
            let mixed = (mixed ^ (mixed >> 29)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            image::Rgb([(mixed >> 56) as u8; 3])
        })
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
        answer(cdn, &format!("/small/{seed}"), png.into_inner()).await;
    }
    let danbooru: Vec<Value> = (1..=12)
        .map(|id| {
            json!({
                "id": id, "score": 100 - id, "md5": format!("md5-{id}"), "file_url": at(&format!("/full/{id}")),
                "file_ext": "png", "image_width": 2512, "image_height": 1839, "tag_string": "triforce zelda",
                "media_asset": { "variants": [{ "type": "360x360", "url": at(&format!("/small/{id}")) }] },
            })
        })
        .collect();
    // Danbooru's next six are what it would show after that.
    let safebooru: Vec<Value> = (1..=6)
        .chain(13..=18)
        .chain(7..=12)
        .chain([19])
        .zip(0..)
        .map(|(id, place)| {
            json!({
                "id": id, "score": 100 - place, "hash": format!("md5-{id}"), "width": 2512, "height": 1839,
                "image": "a.jpg", "tags": "triforce zelda", "file_url": at(&format!("/other/{id}")),
                "preview_url": at(&format!("/small/{id}")),
            })
        })
        .collect();
    let first_page = |place: &'static str, name: &'static str, number: &'static str, posts: Vec<Value>| {
        Mock::given(path(place))
            .and(query_param(name, number))
            .and(query_param_contains("tags", "triforce* "))
            .respond_with(ResponseTemplate::new(200).set_body_json(posts))
            .mount(cdn)
    };
    first_page("/danbooru/posts.json", "page", "1", danbooru).await;
    first_page("/safebooru/index.php", "pid", "0", safebooru).await;
    answer(cdn, "/danbooru/posts.json", "[]").await;
    answer(cdn, "/safebooru/index.php", "[]").await;
    answer(cdn, "/bluesky/xrpc/app.bsky.feed.searchPosts", "{}").await;
    answer(cdn, "/deviantart/rss.xml", "").await;
    // On a server of its own: what waits for one that refuses isn't sent.
    let wiki = MockServer::start().await;
    Mock::given(path("/w/api.php"))
        .and(query_param("meta", "siteinfo"))
        .respond_with(ResponseTemplate::new(429))
        .up_to_n_times(2)
        .mount(&wiki)
        .await;
    Mock::given(path("/w/api.php"))
        .and(query_param("gsroffset", "0"))
        .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "query": { "pages": [{
            "title": "File:Triforce Artwork.png",
            "imageinfo": [{ "width": 2400, "height": 1700, "url": at("/full/20"), "thumburl": at("/small/20"),
                "mime": "image/png" }],
        }] } })))
        .mount(&wiki)
        .await;
    answer(&wiki, "/w/api.php", r#"{ "query": { "general": {} } }"#).await;

    let dir = tempfile::tempdir().unwrap();
    let http = servers.http();
    let theme = Theme {
        search: "zelda".into(),
        wikis: wiki.uri(),
        ..Theme::default()
    };
    let row = wanting_row(&["Triforce"]);
    // The app starts another each time.
    let finder = || Finder::new(&http, theme.clone(), None, dir.path());
    let mut shown = finder().find(&row, Some("Triforce")).await;
    let mut rest = find::Rest::default();
    let mut counts = vec![shown.len()];
    for _ in 0..3 {
        let more = finder().find_more(&row, "Triforce", &shown, &mut rest).await;
        find::add(&mut shown, more);
        counts.push(shown.len());
    }
    assert_eq!(counts, [6, 18, 20, 20]);
    assert!(rest.has_ended());
}

/// With a shape to look for, no other is found: by the site where it can, or by what
/// it says of a picture, or else by the small picture.
#[tokio::test]
async fn looks_for_one_shape_of_themed_art() {
    let servers = Servers::start().await;
    let cdn = &servers.cdn;
    let at = |path: &str| format!("{}{path}", cdn.uri());
    answer(cdn, "/small/1", picture(1)).await;
    answer(cdn, "/small/2", picture(2)).await;
    Mock::given(path("/danbooru-nsfw/posts.json"))
        .and(query_param("tags", "*triforce* *zelda* ratio:0.49..0.85"))
        .respond_with(ResponseTemplate::new(200).set_body_string("[]"))
        .expect(1)
        .mount(cdn)
        .await;
    answer(cdn, "/danbooru-nsfw/posts.json", "[]").await;
    answer(cdn, "/deviantart/rss.xml", "").await;
    let wallpaper = |width: u32| {
        json!({
            "url": "https://wallhaven.cc/w/a", "dimension_x": width, "dimension_y": 3000,
            "path": at(&format!("/full/{width}")), "thumbs": { "original": at("/small/1") },
        })
    };
    Mock::given(path("/wallhaven/api/v1/search"))
        .and(query_param("ratios", "portrait"))
        .respond_with(
            ResponseTemplate::new(200)
                .set_body_json(json!({ "data": [wallpaper(2900), wallpaper(2000), wallpaper(1200)] })),
        )
        .mount(cdn)
        .await;
    answer(
        cdn,
        "/wallhaven/api/v1/search",
        json!({ "data": [wallpaper(2900), wallpaper(2000)] }).to_string(),
    )
    .await;
    // Four artworks are enough of them, but not if they're the wrong shape.
    let file = |index: u32, width: u32, height: u32| {
        json!({
            "title": format!("File:Triforce Artwork {index}.png"), "index": index,
            "imageinfo": [{ "width": width, "height": height, "url": at(&format!("/full/wiki{index}")),
                "thumburl": at("/small/3"), "mime": "image/png" }],
        })
    };
    answer(cdn, "/small/3", picture(3)).await;
    let wiki = |words: &'static str, files: Vec<Value>| {
        Mock::given(path("/w/api.php"))
            .and(query_param("gsrsearch", words))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "query": { "pages": files } })))
            .mount(cdn)
    };
    wiki(
        "Triforce artwork",
        (1..=4).map(|index| file(index, 2400, 1700)).collect(),
    )
    .await;
    wiki("Triforce", vec![file(5, 1700, 2400)]).await;
    answer(cdn, "/w/api.php", r#"{ "query": { "general": {} } }"#).await;
    let post = |small: &str, aspect: Value| {
        json!({
            "uri": "at://a/b/c", "author": { "handle": "joan.example" }, "record": { "text": "Triforce" },
            "embed": { "images": [{ "thumb": at(small), "fullsize": at(&format!("{small}/full")), "aspectRatio": aspect }] },
        })
    };
    // Its shape is all it says, and then the small picture isn't fetched.
    Mock::given(path("/small/wide"))
        .respond_with(ResponseTemplate::new(200))
        .expect(0)
        .mount(cdn)
        .await;
    answer(
        cdn,
        "/bluesky/xrpc/app.bsky.feed.searchPosts",
        json!({ "posts": [
            post("/small/wide", json!({ "width": 4, "height": 3 })),
            post("/small/2", Value::Null),
        ] })
        .to_string(),
    )
    .await;

    let dir = tempfile::tempdir().unwrap();
    let http = servers.http();
    let theme = Theme {
        search: "zelda".into(),
        wikis: cdn.uri(),
        shape: Some(ArtShape::Tall),
        ..Theme::default()
    };
    let finder = Finder::new(&http, theme, None, dir.path()).allowing_nsfw(true);
    let found = finder.find(&wanting_row(&["Triforce"]), None).await;
    let images: Vec<&str> = found.iter().map(|art| art.image.rsplit('/').next().unwrap()).collect();
    assert_eq!(images, ["wiki5", "2000"]);

    // A card can want another shape than its deck does. Wallhaven can't be asked for this one.
    let row = BoardRow {
        shape: RowShape::Square,
        ..wanting_row(&["Triforce"])
    };
    let found = finder.find(&row, None).await;
    assert_eq!(found.len(), 1);
    assert!(found[0].image.ends_with("/2900"));
}

/// A search that's stopped hands on nothing more.
#[tokio::test]
async fn stops_looking_for_themed_art() {
    let servers = Servers::start().await;
    let http = servers.http();
    let dir = tempfile::tempdir().unwrap();
    let finder = Finder::new(&http, Theme::default(), None, dir.path());
    let cancel = CancellationToken::new();
    cancel.cancel();
    finder
        .find_all(vec![0], &cancel, &|_| Some(wanting_row(&["Triforce"])), &|_, _| {
            panic!("found after it was stopped")
        })
        .await;
}

/// A site that refuses isn't asked by the rows that were waiting for it, and one
/// wiki's refusal isn't the others'.
#[tokio::test]
async fn leaves_a_site_that_refuses_alone() {
    let servers = Servers::start().await;
    let (cdn, danbooru, other) = (&servers.cdn, MockServer::start().await, MockServer::start().await);
    answer(cdn, "/bluesky/xrpc/app.bsky.feed.searchPosts", "{}").await;
    Mock::given(path("/posts.json"))
        .respond_with(ResponseTemplate::new(403))
        .expect(1)
        .mount(&danbooru)
        .await;
    for (server, status) in [(&other, 403), (cdn, 200)] {
        Mock::given(path("/w/api.php"))
            .and(query_param("meta", "siteinfo"))
            .respond_with(ResponseTemplate::new(200).set_body_json(json!({ "query": { "general": {} } })))
            .expect(1)
            .mount(server)
            .await;
        Mock::given(path("/w/api.php"))
            .and(query_param("generator", "search"))
            .respond_with(ResponseTemplate::new(status).set_body_json(json!({})))
            .expect(if status == 403 { 1..=1 } else { 4..=99 })
            .mount(server)
            .await;
    }
    let dir = tempfile::tempdir().unwrap();
    let http = servers.http_with(|config| {
        config.endpoints.danbooru = danbooru.uri();
        // Long enough for the other rows to be waiting when the first is refused.
        config.search_spacing = Duration::from_millis(40);
    });
    let theme = Theme {
        wikis: format!("{}, {}", other.uri(), cdn.uri()),
        ..Theme::default()
    };
    let finder = Finder::new(&http, theme, None, dir.path());
    let row = |at: u32| {
        Some(wanting_row(&[
            ["Triforce", "Goron Mask", "Rupee", "Tingle"][at as usize]
        ]))
    };
    finder
        .find_all(vec![0, 1, 2, 3], &CancellationToken::new(), &row, &|_, art| {
            assert!(art.unwrap().is_empty());
        })
        .await;
    let host = other.uri().replace("http://", "");
    let sites: Vec<String> = finder.trouble().into_iter().map(|trouble| trouble.site).collect();
    assert!(
        sites.contains(&host) && sites.contains(&"Danbooru".to_owned()),
        "{sites:?}"
    );
}
