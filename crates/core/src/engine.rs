//! A download run: turns an input into jobs, one per card asked for, and works
//! through them a few at a time, reporting each job's progress as it goes.

use std::{
    collections::{HashMap, HashSet},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicU64, Ordering},
        Mutex,
    },
    time::{Instant, SystemTime},
};

use futures::{channel::mpsc, stream, StreamExt};
use serde::{Deserialize, Serialize};
use tokio::sync::{oneshot, Notify};
use tokio_util::sync::CancellationToken;
use ts_rs::TS;

use crate::{
    card::{Card, RelatedPart},
    carddb::{CardDb, NameQuery},
    decks::deck_cards,
    faces::{plan_faces, whole_card, FacePlan, UNKNOWN_ARTIST},
    full_card::FullCards,
    history::{History, Remembered},
    http::{Http, ImageKind},
    imagesize::{image_size, ImageSize},
    list::{parse_list, CardLine, SkippedLine},
    manual::{self, refetch_found_copy, FoundCopyAt, Refetched, Site},
    mtgpics::{self, Artists, MtgpicsArt},
    naming::{file_stem, sanitize, NameParts},
    presets::preset_names,
    scryfall::{self, Direction, Identifier, SearchOptions, Unique},
    settings::{Printing, Settings, SourceMode, TokenImport},
    Result,
};

/// How many cards are worked on at once. The rate limits set the real pace;
/// this only keeps a few downloads streaming while lookups wait their turn.
pub const CONCURRENCY: usize = 4;
/// The most cards a Scryfall search is followed to.
pub const MAX_SEARCH_CARDS: usize = 5000;
/// The most printings fetched for one name (basic lands have hundreds of arts).
const MAX_PRINTINGS: usize = 1750;
/// How many cards a page of Scryfall search results holds.
const SEARCH_PAGE: usize = 175;

/// What to download.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize, TS)]
#[serde(tag = "kind", rename_all = "camelCase")]
#[ts(export)]
pub enum RunInput {
    /// A card list, one card per line. With [`Settings::list_folders`] on, its
    /// art is saved in a folder of this name inside the output folder.
    List {
        text: String,
        #[serde(default)]
        #[ts(optional)]
        folder: Option<String>,
    },
    /// Every card a Scryfall search matches.
    Search { query: String },
    /// A ready-made list, by [`crate::presets::PresetInfo::id`].
    Preset { id: String },
    /// A preconstructed deck's cards, by [`crate::decks::DeckSummary::file_name`].
    /// With [`Settings::list_folders`] on, its art is saved in a folder of
    /// this name inside the output folder.
    Deck {
        #[serde(rename = "fileName")]
        file_name: String,
        #[serde(default)]
        #[ts(optional)]
        folder: Option<String>,
    },
}

impl RunInput {
    /// The folder inside the output folder a list or deck asked to be saved in.
    pub fn folder(&self) -> Option<&str> {
        match self {
            Self::List { folder, .. } | Self::Deck { folder, .. } => folder.as_deref(),
            Self::Search { .. } | Self::Preset { .. } => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, TS)]
#[serde(tag = "event", rename_all = "camelCase")]
#[ts(export)]
pub enum RunEvent {
    /// The jobs a run will work through, all queued.
    Planned {
        jobs: Vec<JobInfo>,
        skipped: Vec<SkippedLine>,
        /// The folder this run saves to.
        folder: String,
    },
    /// A job's status changed.
    Job { id: u32, status: JobStatus },
    /// The run couldn't start: a search failed, say.
    Error { message: String },
    /// The tokens and emblems the run's cards make, by label, which it
    /// doesn't have already: sent once every job's cards are known, when
    /// [`Settings::tokens`] says to ask. The run adds them if the answer it
    /// was given says yes.
    TokensFound { tokens: Vec<String> },
    /// More jobs, queued at the end of the run: the tokens and emblems its
    /// cards make. Their ids carry on from the last job's.
    Added { jobs: Vec<JobInfo> },
    /// The website MTGPics links for `artist`, as a saved file names them;
    /// `null` when it links none. Sent once per artist, as their art is saved,
    /// when the run was given MTGPics' list of artists ([`Local::artists`]).
    /// An artist whose website couldn't be looked up gets none.
    ArtistWebsite { artist: String, website: Option<String> },
    /// The run is over, cancelled or not. Always the last event.
    Finished { summary: RunSummary },
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct JobInfo {
    pub id: u32,
    /// `Name (SET) 123`, or as much of it as the line gave.
    pub label: String,
    /// A line the list parser reads back as this card, for retrying it.
    pub line: String,
    /// How many images it should save, when its card is known before it starts.
    pub images: Option<u32>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(tag = "state", rename_all = "camelCase")]
#[ts(export)]
pub enum JobStatus {
    Queued,
    /// Looking the card up on Scryfall.
    Resolving,
    /// Finding and saving its art: `images` of them, unless some can't be found.
    Downloading {
        images: u32,
    },
    /// At least one image saved. `missing` names faces that weren't.
    Done {
        files: Vec<SavedFile>,
        missing: Vec<String>,
    },
    Failed {
        error: String,
    },
    Cancelled,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub enum ArtSource {
    Mtgpics,
    Scryfall,
    /// An image the user found themselves, anywhere on the web, and saved in
    /// place of Scryfall's; see [`crate::manual`].
    Web,
}

impl ArtSource {
    /// The folder its art goes in, with [`Settings::source_folders`] on.
    fn folder(self) -> &'static str {
        match self {
            Self::Mtgpics => "mtgpics",
            Self::Scryfall => "scryfall",
            Self::Web => "web",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct SavedFile {
    pub path: String,
    /// The name of the face this is the art of.
    pub face: String,
    /// Which of the card's images it is, from 0; see [`FacePlan::index`].
    pub face_index: u32,
    pub source: ArtSource,
    pub set: String,
    pub number: String,
    pub artist: String,
    /// The image's size in pixels, if its header could be read.
    pub size: Option<ImageSize>,
    /// The page a [`ArtSource::Web`] image was saved from.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub page: Option<String>,
    /// Where the user started looking for a [`ArtSource::Web`] image, when
    /// it's known: Google Lens, the artist on ArtStation, and so on.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub site: Option<Site>,
    /// Whether this is one half of a split card, with its own painting; see
    /// [`FacePlan::is_split_half`]. Left out when it isn't.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub split_half: bool,
    /// Whether this is an image of the whole card, frame and all: one the
    /// user saved though the check said so ([`crate::manual::Doubt::CardScan`]),
    /// or Scryfall's full card scan of a card [`Settings::full_card_query`]
    /// matches, saved as [`Settings::full_card`] says. Left out when it isn't.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub whole_card: bool,
    /// The address the image was downloaded from, when it can be downloaded
    /// from there again: not a page's `blob:` or `data:` image.
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub url: Option<String>,
    /// Scryfall's illustration id for the face's artwork, whatever the image's
    /// source; see [`FacePlan::illustration_id`].
    #[serde(skip_serializing_if = "Option::is_none")]
    #[ts(optional)]
    pub illustration: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, TS)]
#[serde(rename_all = "camelCase")]
#[ts(export)]
pub struct RunSummary {
    pub jobs: u32,
    /// Jobs with every image saved.
    pub done: u32,
    /// Jobs with some images saved and some missing.
    pub partial: u32,
    pub failed: u32,
    pub cancelled: u32,
    pub mtgpics_files: u32,
    pub scryfall_files: u32,
    /// Images the user found themselves, saved again from where they were.
    pub web_files: u32,
    pub seconds: f64,
}

/// What a job was asked for.
enum Request {
    /// A card from a list. `card` is filled in by the batched lookup.
    Line { line: CardLine, card: Option<Card> },
    /// A card a search already found.
    Card(Card),
}

struct Job {
    id: u32,
    request: Request,
}

/// A job waiting its turn to download.
struct QueuedJob {
    id: u32,
    cards: Cards,
}

/// A queued job's cards: known when it was queued, or being looked up ahead
/// of its turn, so every job's are known well before the downloads end.
enum Cards {
    Known(Vec<Card>),
    LookedUp(oneshot::Receiver<std::result::Result<Vec<Card>, JobStatus>>),
}

/// Everything a job reads while it runs.
struct Context<'a> {
    http: &'a Http,
    settings: &'a Settings,
    /// Scryfall's card data, kept locally; asked before Scryfall itself is.
    cards: Option<&'a CardDb>,
    /// Where each printing's MTGPics art was found before.
    history: Option<&'a History>,
    /// Which cards get Scryfall's full card scan, when the settings ask for it.
    full_cards: Option<FullCards>,
    /// The folder art is saved under: the output folder, or a list's folder in it.
    output_dir: PathBuf,
    cache: mtgpics::Cache,
    paths: PathReserver,
    /// Gathers the tokens the run's cards make, when it may add them.
    scout: Option<&'a Scout>,
    emit: &'a (dyn Fn(RunEvent) + Sync),
}

/// What a run reads, and keeps, on disk between runs. Without either, it asks
/// Scryfall and MTGPics about everything.
#[derive(Clone, Copy, Default)]
pub struct Local<'a> {
    /// The local copy of Scryfall's card data. A list's cards are looked up in
    /// it; Scryfall is asked about the rest: cards newer than the copy,
    /// misspelt names, and every card when there's no copy yet.
    pub cards: Option<&'a CardDb>,
    /// The log of where each printing's MTGPics art was found, so it's saved
    /// from there next time rather than found again.
    pub history: Option<&'a History>,
    /// MTGPics' list of artists, to look up the website of each artist whose
    /// art is saved ([`RunEvent::ArtistWebsite`]). Without it, none is.
    pub artists: Option<&'a Artists>,
}

/// Runs `input` to the end, or until `cancel` is cancelled, sending each change
/// to `emit`. The last event is always [`RunEvent::Finished`].
///
/// With [`Settings::tokens`] set to ask, `tokens` is where the answer to
/// [`RunEvent::TokensFound`] comes from: `true` adds the tokens. Without one
/// there's no one to ask, so none are looked for; a sender dropped unanswered
/// is a no.
pub async fn run(
    http: &Http,
    input: RunInput,
    settings: &Settings,
    local: Local<'_>,
    cancel: &CancellationToken,
    tokens: Option<oneshot::Receiver<bool>>,
    emit: &(dyn Fn(RunEvent) + Sync),
) -> RunSummary {
    let started = Instant::now();
    let output_dir = output_dir(&input, settings);
    let planned = tokio::select! {
        biased;
        _ = cancel.cancelled() => Ok(None),
        planned = plan(http, input, settings) => planned.map(Some),
    };
    let (mut jobs, skipped) = match planned {
        Ok(Some(planned)) => planned,
        Ok(None) => return finish(Vec::new(), started, emit),
        Err(error) => {
            emit(RunEvent::Error {
                message: error.to_string(),
            });
            return finish(Vec::new(), started, emit);
        }
    };
    // Cards a list names a set for are found in the card data, before the
    // jobs are announced so each says how many images it will save; the rest
    // are looked up on Scryfall together, 75 to a request.
    let mut batched: Vec<(usize, Identifier)> = Vec::new();
    for (index, job) in jobs.iter_mut().enumerate() {
        let Request::Line { line, card } = &mut job.request else {
            continue;
        };
        let Some(id) = identifier(line) else {
            continue;
        };
        match local.cards.and_then(|db| find_local(db, &id)) {
            Some(found) => *card = Some(found),
            None => batched.push((index, id)),
        }
    }
    emit(RunEvent::Planned {
        jobs: jobs.iter().map(|job| job.info(settings)).collect(),
        skipped,
        folder: output_dir.to_string_lossy().into_owned(),
    });

    if !batched.is_empty() {
        for (index, _) in &batched {
            emit(RunEvent::Job {
                id: jobs[*index].id,
                status: JobStatus::Resolving,
            });
        }
        let identifiers: Vec<Identifier> = batched.iter().map(|(_, id)| id.clone()).collect();
        let found = tokio::select! {
            biased;
            _ = cancel.cancelled() => Vec::new(),
            found = scryfall::collection(http, &identifiers) => found,
        };
        for ((index, _), card) in batched.iter().zip(found) {
            if let Request::Line { card: slot, .. } = &mut jobs[*index].request {
                *slot = card;
            }
        }
    }

    // Which cards get the full card scan, asked of every card known now and
    // every name still to look up, together. A search that fails isn't the
    // end: what it didn't answer is asked card by card.
    let full_cards = FullCards::from_settings(settings);
    if let Some(full_cards) = &full_cards {
        let mut cards = Vec::new();
        let mut names = Vec::new();
        for job in &jobs {
            match &job.request {
                Request::Card(card) | Request::Line { card: Some(card), .. } => cards.push(card),
                Request::Line { line, card: None } => names.push(line.name.as_str()),
            }
        }
        tokio::select! {
            biased;
            _ = cancel.cancelled() => {}
            _ = full_cards.precheck(http, &cards, &names) => {}
        }
    }

    // The tokens the cards make are looked for only when they may be added:
    // `Some(None)` adds them without asking.
    let answer = match settings.tokens {
        TokenImport::Never => None,
        TokenImport::Always => Some(None),
        TokenImport::Ask => tokens.map(Some),
    };
    let scout = answer.is_some().then(|| Scout::new(jobs.len()));
    let next_id = u32::try_from(jobs.len()).unwrap_or(u32::MAX).saturating_add(1);

    let context = Context {
        http,
        settings,
        cards: local.cards,
        history: local.history,
        full_cards,
        output_dir,
        cache: mtgpics::Cache::default(),
        paths: PathReserver::default(),
        scout: scout.as_ref(),
        emit,
    };
    let context = &context;
    // The jobs, queued: the run's own, then any tokens added once they're
    // known. The queue ends once nothing more can be added to it. A list's
    // lines whose cards aren't known yet are looked up ahead of their turn.
    let (queue, queued) = mpsc::unbounded::<QueuedJob>();
    let mut lookups = Vec::new();
    for Job { id, request } in jobs {
        let cards = match request {
            Request::Card(card) | Request::Line { card: Some(card), .. } => {
                if let Some(scout) = context.scout {
                    scout.found(id, std::slice::from_ref(&card));
                }
                Cards::Known(vec![card])
            }
            Request::Line { line, card: None } => {
                let (found, cards) = oneshot::channel();
                lookups.push((id, line, found));
                Cards::LookedUp(cards)
            }
        };
        let _ = queue.unbounded_send(QueuedJob { id, cards });
    }
    let looked_up = stream::iter(lookups).for_each_concurrent(CONCURRENCY, |(id, line, found)| async move {
        let status = |status| emit(RunEvent::Job { id, status });
        status(JobStatus::Resolving);
        let cards = look_up(&line, context).await;
        if let Some(scout) = context.scout {
            scout.found(id, cards.as_deref().unwrap_or_default());
        }
        // Queued until its turn to download comes; a failure is its last word.
        status(match &cards {
            Ok(_) => JobStatus::Queued,
            Err(failed) => failed.clone(),
        });
        let _ = found.send(cards);
    });
    let looked_up = async {
        tokio::select! {
            biased;
            _ = cancel.cancelled() => {}
            () = looked_up => {}
        }
    };
    let tokens_added = add_tokens(
        Added {
            http,
            settings,
            cards: local.cards,
            emit,
            next_id,
        },
        scout.as_ref(),
        answer,
        queue,
    );
    // Over, cancelled or not, it drops the queue's sender, so the queue ends
    // once its jobs are done.
    let tokens_added = async {
        tokio::select! {
            biased;
            _ = cancel.cancelled() => {}
            () = tokens_added => {}
        }
    };
    // Each artist whose art is saved, once, for their website to be looked up.
    let (artists_found, mut artists_to_ask) = tokio::sync::mpsc::unbounded_channel::<String>();
    let asked = Mutex::new(HashSet::new());
    let asked = &asked;
    let jobs_done = async move {
        let statuses = queued
            .map(|job| {
                let artists_found = &artists_found;
                async move {
                    let id = job.id;
                    let (status, reported) = tokio::select! {
                        biased;
                        _ = cancel.cancelled() => (JobStatus::Cancelled, false),
                        outcome = process(job, context) => outcome,
                    };
                    if !reported {
                        emit(RunEvent::Job {
                            id,
                            status: status.clone(),
                        });
                    }
                    if let (JobStatus::Done { files, .. }, Some(_)) = (&status, local.artists) {
                        let mut asked = asked.lock().unwrap_or_else(|p| p.into_inner());
                        for file in files {
                            if file.artist != UNKNOWN_ARTIST && asked.insert(file.artist.clone()) {
                                let _ = artists_found.send(file.artist.clone());
                            }
                        }
                    }
                    status
                }
            })
            .buffer_unordered(CONCURRENCY)
            .collect::<Vec<_>>()
            .await;
        // No more artists: the lookups end once they've caught up.
        drop(artists_found);
        statuses
    };
    let websites = async {
        let Some(artists) = local.artists else {
            return;
        };
        while let Some(artist) = artists_to_ask.recv().await {
            match manual::artist_website(http, local.history, artists, &artist).await {
                Ok(website) => emit(RunEvent::ArtistWebsite { artist, website }),
                // MTGPics can't be asked: the rest are left for the buttons
                // to look up when clicked.
                Err(_) => break,
            }
        }
    };
    let websites = async {
        tokio::select! {
            biased;
            _ = cancel.cancelled() => {}
            _ = websites => {}
        }
    };
    let (statuses, (), (), ()) = tokio::join!(jobs_done, looked_up, websites, tokens_added);
    finish(statuses, started, emit)
}

/// What [`add_tokens`] reads.
struct Added<'a> {
    http: &'a Http,
    settings: &'a Settings,
    cards: Option<&'a CardDb>,
    emit: &'a (dyn Fn(RunEvent) + Sync),
    /// The first token job's id.
    next_id: u32,
}

/// Once every planned job's cards are known, looks up the tokens they make
/// and, if `answer` says to (`Some(None)` without asking), queues a job for
/// each. Drops `queue` when it's done.
async fn add_tokens(
    run: Added<'_>,
    scout: Option<&Scout>,
    answer: Option<Option<oneshot::Receiver<bool>>>,
    queue: mpsc::UnboundedSender<QueuedJob>,
) {
    let (Some(scout), Some(answer)) = (scout, answer) else {
        return;
    };
    let parts = scout.tokens().await;
    if parts.is_empty() {
        return;
    }
    let found = look_up_tokens(run.http, run.cards, &parts).await;
    if found.is_empty() {
        return;
    }
    if let Some(answer) = answer {
        (run.emit)(RunEvent::TokensFound {
            tokens: found.iter().map(Card::label).collect(),
        });
        if !answer.await.unwrap_or(false) {
            return;
        }
    }
    let added: Vec<Job> = (run.next_id..)
        .zip(found)
        .map(|(id, card)| Job {
            id,
            request: Request::Card(card),
        })
        .collect();
    (run.emit)(RunEvent::Added {
        jobs: added.iter().map(|job| job.info(run.settings)).collect(),
    });
    for Job { id, request } in added {
        if let Request::Card(card) = request {
            let _ = queue.unbounded_send(QueuedJob {
                id,
                cards: Cards::Known(vec![card]),
            });
        }
    }
}

/// How many cards a Scryfall search would download, with these settings.
pub async fn count_search(http: &Http, query: &str, settings: &Settings) -> Result<u32> {
    scryfall::count(http, query, &search_options(settings, None)).await
}

fn finish(statuses: Vec<JobStatus>, started: Instant, emit: &(dyn Fn(RunEvent) + Sync)) -> RunSummary {
    let mut summary = RunSummary {
        jobs: statuses.len() as u32,
        seconds: started.elapsed().as_secs_f64(),
        ..RunSummary::default()
    };
    for status in &statuses {
        match status {
            JobStatus::Done { files, missing } => {
                if missing.is_empty() {
                    summary.done += 1;
                } else {
                    summary.partial += 1;
                }
                for file in files {
                    match file.source {
                        ArtSource::Mtgpics => summary.mtgpics_files += 1,
                        ArtSource::Scryfall => summary.scryfall_files += 1,
                        ArtSource::Web => summary.web_files += 1,
                    }
                }
            }
            JobStatus::Failed { .. } => summary.failed += 1,
            JobStatus::Cancelled => summary.cancelled += 1,
            JobStatus::Queued | JobStatus::Resolving | JobStatus::Downloading { .. } => {}
        }
    }
    emit(RunEvent::Finished {
        summary: summary.clone(),
    });
    summary
}

async fn plan(http: &Http, input: RunInput, settings: &Settings) -> Result<(Vec<Job>, Vec<SkippedLine>)> {
    let numbered =
        |requests: Vec<Request>| -> Vec<Job> { (1..).zip(requests).map(|(id, request)| Job { id, request }).collect() };
    let lines = |lines: Vec<CardLine>| {
        lines
            .into_iter()
            .map(|line| Request::Line { line, card: None })
            .collect()
    };
    Ok(match input {
        RunInput::List { text, .. } => {
            let parsed = parse_list(&text);
            (numbered(lines(parsed.cards)), parsed.skipped)
        }
        RunInput::Preset { id } => {
            let names = preset_names(http, &id).await?;
            (
                numbered(lines(names.into_iter().map(CardLine::named).collect())),
                Vec::new(),
            )
        }
        RunInput::Deck { file_name, .. } => {
            let deck = deck_cards(http, &file_name).await?;
            (numbered(lines(deck.lines)), Vec::new())
        }
        RunInput::Search { query } => {
            let results = scryfall::search(http, &query, &search_options(settings, None), MAX_SEARCH_CARDS).await?;
            (
                numbered(results.cards.into_iter().map(Request::Card).collect()),
                Vec::new(),
            )
        }
    })
}

impl Job {
    fn info(&self, settings: &Settings) -> JobInfo {
        let (label, line, card) = match &self.request {
            Request::Line { line, card } => (line.label(), line.line.clone(), card.as_ref()),
            Request::Card(card) => (card.label(), card.label(), Some(card)),
        };
        JobInfo {
            id: self.id,
            label,
            line,
            images: card.map(|card| image_count(std::slice::from_ref(card), settings)),
        }
    }
}

/// How many images saving `cards` should make: one per face that has its own art.
fn image_count(cards: &[Card], settings: &Settings) -> u32 {
    let faces: usize = cards.iter().map(|card| plan_faces(card, settings).len()).sum();
    u32::try_from(faces).unwrap_or(u32::MAX)
}

/// Where a run saves: the output folder, or for a list or deck with
/// [`Settings::list_folders`] on and a folder name, that folder inside it.
fn output_dir(input: &RunInput, settings: &Settings) -> PathBuf {
    output_dir_for(input.folder(), settings)
}

/// Where a run with these settings saves, for a list named `list_folder` or
/// for any other input.
pub fn output_dir_for(list_folder: Option<&str>, settings: &Settings) -> PathBuf {
    let base = PathBuf::from(&settings.output_dir);
    match list_folder {
        Some(folder) if settings.list_folders && !folder.trim().is_empty() => base.join(sanitize(folder)),
        _ => base,
    }
}

/// What to batch-look-up a line as: lines that give a set.
fn identifier(line: &CardLine) -> Option<Identifier> {
    let set = line.set.clone()?;
    Some(match &line.number {
        Some(number) => Identifier::SetNumber {
            set,
            collector_number: number.clone(),
        },
        None => Identifier::NameSet {
            name: line.name.clone(),
            set,
        },
    })
}

/// A line that gives a set, found in the card data. A miss, or a database
/// that can't be read, leaves it to Scryfall.
fn find_local(db: &CardDb, id: &Identifier) -> Option<Card> {
    match id {
        Identifier::Id { id } => db.by_id(id),
        Identifier::SetNumber { set, collector_number } => db.by_number(set, collector_number),
        Identifier::NameSet { name, set } => db.by_name_in_set(name, set),
        Identifier::Name { .. } => return None,
    }
    .ok()
    .flatten()
}

fn search_options(settings: &Settings, by_release: Option<Direction>) -> SearchOptions {
    SearchOptions {
        unique: if settings.unique_art {
            Unique::Art
        } else {
            Unique::Prints
        },
        include_extras: settings.include_extras,
        by_release,
    }
}

/// A list line's cards, or how the job failed if they can't be found.
async fn look_up(line: &CardLine, context: &Context<'_>) -> std::result::Result<Vec<Card>, JobStatus> {
    match resolve(line, context).await {
        Ok(cards) if cards.is_empty() => Err(JobStatus::Failed {
            error: "Not found on Scryfall".into(),
        }),
        Ok(cards) => Ok(cards),
        Err(error) => Err(JobStatus::Failed {
            error: format!("Scryfall: {error}"),
        }),
    }
}

/// Saves a queued job's art once its cards are known, and says how it went,
/// and whether the job has said so already: one whose lookup failed has.
async fn process(job: QueuedJob, context: &Context<'_>) -> (JobStatus, bool) {
    let cards = match job.cards {
        Cards::Known(cards) => cards,
        Cards::LookedUp(cards) => match cards.await {
            Ok(Ok(cards)) => cards,
            Ok(Err(failed)) => return (failed, true),
            // The lookups were cancelled.
            Err(_) => return (JobStatus::Cancelled, false),
        },
    };
    (download(job.id, cards, context).await, false)
}

/// Saves the art of a job's cards.
async fn download(id: u32, cards: Vec<Card>, context: &Context<'_>) -> JobStatus {
    let emit = |status| (context.emit)(RunEvent::Job { id, status });

    // Each card with the settings it's saved with: the full card scan's, for
    // a card the full-card query matches. Those skip MTGPics, or only stand
    // in for Scryfall's art where MTGPics has none.
    let mut planned = Vec::with_capacity(cards.len());
    for card in cards {
        let full = match &context.full_cards {
            Some(full_cards) => match full_cards.matches(context.http, &card).await {
                Ok(true) => Some(full_cards.settings()),
                Ok(false) => None,
                Err(error) => {
                    return JobStatus::Failed {
                        error: format!("Scryfall couldn't check the full-card query: {error}"),
                    }
                }
            },
            None => None,
        };
        planned.push((card, full));
    }
    let images: usize = planned
        .iter()
        .map(|(card, full)| plan_faces(card, full.unwrap_or(context.settings)).len())
        .sum();
    emit(JobStatus::Downloading {
        images: u32::try_from(images).unwrap_or(u32::MAX),
    });
    let mut files = Vec::new();
    let mut missing = Vec::new();
    let mut errors = Vec::new();
    let skips_mtgpics = context.full_cards.as_ref().is_some_and(FullCards::skips_mtgpics);
    for (card, full) in &planned {
        match full {
            Some(full) if skips_mtgpics => {
                save_full_card(card, full, context, &mut files, &mut missing, &mut errors).await;
            }
            Some(full) => download_card(card, full, true, context, &mut files, &mut missing, &mut errors).await,
            None => {
                download_card(
                    card,
                    context.settings,
                    false,
                    context,
                    &mut files,
                    &mut missing,
                    &mut errors,
                )
                .await
            }
        }
    }
    if files.is_empty() {
        JobStatus::Failed {
            error: errors
                .into_iter()
                .next()
                .unwrap_or_else(|| "No art found on MTGPics or Scryfall".into()),
        }
    } else {
        JobStatus::Done { files, missing }
    }
}

/// The printings a list line asks for.
async fn resolve(line: &CardLine, context: &Context<'_>) -> Result<Vec<Card>> {
    let http = context.http;
    let settings = context.settings;
    // A line with a set the batch couldn't match: maybe a misspelling.
    if line.set.is_some() {
        return Ok(scryfall::named_fuzzy(http, &line.name, line.set.as_deref())
            .await?
            .into_iter()
            .collect());
    }
    let direction = match settings.printing {
        Printing::Newest => Direction::Newest,
        Printing::Oldest => Direction::Oldest,
    };
    let local = NameQuery {
        unique_art: settings.unique_art,
        include_extras: settings.include_extras,
        newest_first: direction == Direction::Newest,
    };
    let mut cards = context
        .cards
        .and_then(|db| db.printings(&line.name, local).ok())
        .unwrap_or_default();
    if cards.is_empty() {
        // Only as many as are kept: a basic land has hundreds of printings, at
        // half a second a page.
        let wanted = if settings.download_all {
            MAX_PRINTINGS
        } else if settings.exclude_full_art {
            SEARCH_PAGE
        } else {
            1
        };
        let query = scryfall::exact_name_query(&line.name);
        cards = scryfall::search(http, &query, &search_options(settings, Some(direction)), wanted)
            .await?
            .cards;
    }
    if cards.is_empty() {
        cards.extend(scryfall::named_fuzzy(http, &line.name, None).await?);
    }
    if settings.exclude_full_art {
        cards.retain(|card| !card.full_art);
    }
    if !settings.download_all {
        cards.truncate(1);
    }
    Ok(cards)
}

/// Saves the art of each of `card`'s faces, planned with `settings`: the run's,
/// or those of [`FullCards`] for a card it matches. With `full_scan`, what
/// Scryfall gives is its full card scan, and is marked as the whole card.
async fn download_card(
    card: &Card,
    settings: &Settings,
    full_scan: bool,
    context: &Context<'_>,
    files: &mut Vec<SavedFile>,
    missing: &mut Vec<String>,
    errors: &mut Vec<String>,
) {
    let scryfall_file = |file: SavedFile| SavedFile {
        whole_card: full_scan,
        ..file
    };
    let faces = plan_faces(card, settings);
    let use_mtgpics = settings.sources != SourceMode::ScryfallOnly;
    let history = context.history.filter(|_| use_mtgpics);
    let remembered = history.and_then(|history| history.remembered(card, faces.len()).ok().flatten());
    let mut arts = MtgpicsArts {
        remembered: remembered.as_ref(),
        found: None,
    };
    // Per face, where its MTGPics art was saved from; `None` if it wasn't.
    let mut log = Vec::with_capacity(faces.len());
    let mut mtgpics_failed = false;
    // This card's files start here: a job saves every printing it's asked for.
    let first_file = files.len();
    // A split card's halves MTGPics had no art for: Scryfall has none of a half.
    let mut halves_missing = Vec::new();

    // A split card saved whole before, as Scryfall has it or as MTGPics' one
    // picture of a Room, may have a copy the user found of the whole card.
    // It's used unless they found one of a half since.
    if faces.iter().any(FacePlan::is_split_half) && !faces.iter().any(|face| has_found_by_hand(face, context)) {
        if let Some(file) = found_by_hand(card, &whole_card(card, settings), context, errors).await {
            files.push(file);
            return;
        }
    }

    for (index, face) in faces.iter().enumerate() {
        // An image the user picked themselves comes before anything found for them.
        if let Some(file) = found_by_hand(card, face, context, errors).await {
            files.push(file);
            // MTGPics wasn't asked about this face: log what was known, or,
            // with nothing known, don't log the card as MTGPics having none.
            match remembered.as_ref() {
                Some(remembered) => log.push(remembered.mtgpics.get(index).cloned().flatten()),
                None => {
                    log.push(None);
                    mtgpics_failed = true;
                }
            }
            continue;
        }
        if use_mtgpics {
            match mtgpics_art(card, (index, face), faces.len(), &mut arts, context, errors).await {
                FromMtgpics::Saved(file, url) => {
                    files.push(*file);
                    log.push(Some(url));
                    continue;
                }
                FromMtgpics::None => {}
                FromMtgpics::Failed => mtgpics_failed = true,
            }
        }
        log.push(None);
        if face.is_split_half() {
            halves_missing.push(face.name.clone());
            continue;
        }
        if settings.sources != SourceMode::MtgpicsOnly {
            match &face.scryfall_url {
                Some(url) => match save(card, face, ArtSource::Scryfall, url, context).await {
                    Ok(Some(file)) => {
                        files.push(scryfall_file(file));
                        continue;
                    }
                    Ok(None) => errors.push("Scryfall's image is missing".into()),
                    Err(error) => errors.push(format!("Scryfall: {error}")),
                },
                None => errors.push("Scryfall has no image of this card".into()),
            }
        }
        missing.push(face.name.clone());
    }

    // A split card's halves from MTGPics: its page doesn't always list them
    // in order, and may file the whole card's image under each, as it does
    // Duskmourn's Rooms.
    if halves_missing.is_empty() && faces.iter().any(FacePlan::is_split_half) {
        let halves = match &files[first_file..] {
            [first, second] => split_halves(card, first, second, context).await,
            _ => Halves::AsSaved,
        };
        match halves {
            Halves::AsSaved => {}
            Halves::OnePicture => {
                let second = files.pop().expect("two files");
                let _ = tokio::fs::remove_file(&second.path).await;
                let first = files.pop().expect("two files");
                let whole = whole_card(card, settings);
                match rename_to_face(first, card, &whole, context).await {
                    Ok(file) => files.push(file),
                    Err(error) => {
                        errors.push(error.to_string());
                        missing.push(whole.name);
                    }
                }
            }
            Halves::Swapped => {
                let second = files.pop().expect("two files");
                let first = files.pop().expect("two files");
                match swap_pictures(&first, &second).await {
                    Ok((first, second)) => {
                        files.extend([first, second]);
                        // Logged the right way round, for the next run.
                        log.swap(0, 1);
                    }
                    // Left as they were saved: the wrong way round, but saved.
                    Err(error) => {
                        errors.push(error.to_string());
                        files.extend([first, second]);
                    }
                }
            }
        }
    }

    if !halves_missing.is_empty() {
        if settings.sources == SourceMode::MtgpicsOnly {
            missing.extend(halves_missing);
        } else {
            // Not both halves' art from MTGPics: the whole card, as Scryfall
            // has it, rather than one half from each.
            for file in files.drain(first_file..) {
                let _ = tokio::fs::remove_file(&file.path).await;
            }
            let whole = whole_card(card, settings);
            match &whole.scryfall_url {
                Some(url) => match save(card, &whole, ArtSource::Scryfall, url, context).await {
                    Ok(Some(file)) => files.push(scryfall_file(file)),
                    Ok(None) => {
                        errors.push("Scryfall's image is missing".into());
                        missing.push(whole.name);
                    }
                    Err(error) => {
                        errors.push(format!("Scryfall: {error}"));
                        missing.push(whole.name);
                    }
                },
                None => {
                    errors.push("Scryfall has no image of this card".into());
                    missing.push(whole.name);
                }
            }
        }
    }

    // Logged once MTGPics' answer for every face is known. A face it failed
    // to answer for — a timeout, say — mustn't be logged as one it has no art for.
    if let Some(history) = history.filter(|_| !mtgpics_failed) {
        let checked_at = match (&arts.found, &remembered) {
            (None, Some(remembered)) => remembered.checked_at,
            _ => SystemTime::now(),
        };
        let _ = history.remember(card, &log, checked_at);
    }
}

/// Saves Scryfall's full card scan of each of `card`'s faces, as planned with
/// `full`, the settings of [`FullCards`]: no MTGPics, no copy the user found,
/// and so nothing logged in the history of where MTGPics' art is.
async fn save_full_card(
    card: &Card,
    full: &Settings,
    context: &Context<'_>,
    files: &mut Vec<SavedFile>,
    missing: &mut Vec<String>,
    errors: &mut Vec<String>,
) {
    for face in plan_faces(card, full) {
        match &face.scryfall_url {
            Some(url) => match save(card, &face, ArtSource::Scryfall, url, context).await {
                Ok(Some(file)) => {
                    files.push(SavedFile {
                        whole_card: true,
                        ..file
                    });
                    continue;
                }
                Ok(None) => errors.push("Scryfall's image is missing".into()),
                Err(error) => errors.push(format!("Scryfall: {error}")),
            },
            None => errors.push("Scryfall has no image of this card".into()),
        }
        missing.push(face.name.clone());
    }
}

/// What a split card's two halves saved from MTGPics turned out to be.
enum Halves {
    AsSaved,
    /// One picture twice: the whole card's.
    OnePicture,
    /// Each the other half's painting.
    Swapped,
}

async fn split_halves(card: &Card, first: &SavedFile, second: &SavedFile, context: &Context<'_>) -> Halves {
    let (first_path, second_path) = (Path::new(&first.path), Path::new(&second.path));
    if same_contents(first_path, second_path).await {
        return Halves::OnePicture;
    }
    // A found copy was picked by the user, half by half.
    if first.source != ArtSource::Mtgpics || second.source != ArtSource::Mtgpics {
        return Halves::AsSaved;
    }
    // Scryfall's art crop shows the halves side by side, the first on the left.
    let (Some(crop_url), Some(dir)) = (card.art_crop(0), first_path.parent()) else {
        return Halves::AsSaved;
    };
    let crop = TempFile::beside(dir);
    if !matches!(context.http.download(crop_url, crop.path()).await, Ok(Some(_))) {
        return Halves::AsSaved;
    }
    let paths = (crop.path().to_owned(), first_path.to_owned(), second_path.to_owned());
    let swapped =
        tokio::task::spawn_blocking(move || crate::verify::halves_swapped(&paths.0, &paths.1, &paths.2)).await;
    match swapped {
        Ok(Ok(true)) => Halves::Swapped,
        _ => Halves::AsSaved,
    }
}

/// Swaps two saved images' pictures, so each face's name holds its own: each
/// keeps its type's extension, and its size, source, page and address go with
/// it, while each face keeps its own artwork's id.
/// If a rename fails, the ones done are undone, so both are as they were.
async fn swap_pictures(first: &SavedFile, second: &SavedFile) -> Result<(SavedFile, SavedFile)> {
    let (first_path, second_path) = (PathBuf::from(&first.path), PathBuf::from(&second.path));
    let extension = |path: &Path| path.extension().map(std::ffi::OsStr::to_os_string).unwrap_or_default();
    // The first's picture goes under the second's name, and the other way round.
    let first_picture_to = second_path.with_extension(extension(&first_path));
    let second_picture_to = first_path.with_extension(extension(&second_path));
    let parked = first_path.with_extension("swapping.part");
    tokio::fs::rename(&first_path, &parked).await?;
    if let Err(error) = tokio::fs::rename(&second_path, &second_picture_to).await {
        let _ = tokio::fs::rename(&parked, &first_path).await;
        return Err(error.into());
    }
    if let Err(error) = tokio::fs::rename(&parked, &first_picture_to).await {
        let _ = tokio::fs::rename(&second_picture_to, &second_path).await;
        let _ = tokio::fs::rename(&parked, &first_path).await;
        return Err(error.into());
    }
    let path = |path: &Path| path.to_string_lossy().into_owned();
    Ok((
        SavedFile {
            path: path(&second_picture_to),
            face: first.face.clone(),
            face_index: first.face_index,
            artist: first.artist.clone(),
            illustration: first.illustration.clone(),
            ..second.clone()
        },
        SavedFile {
            path: path(&first_picture_to),
            face: second.face.clone(),
            face_index: second.face_index,
            artist: second.artist.clone(),
            illustration: second.illustration.clone(),
            ..first.clone()
        },
    ))
}

/// Whether two files hold the same bytes.
async fn same_contents(a: &Path, b: &Path) -> bool {
    match (tokio::fs::read(a).await, tokio::fs::read(b).await) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

/// Moves a saved image to where `face`'s image from the same source goes, and
/// says it's that face's.
async fn rename_to_face(file: SavedFile, card: &Card, face: &FacePlan, context: &Context<'_>) -> Result<SavedFile> {
    let settings = context.settings;
    let dir = face_dir(&context.output_dir, settings, file.source, face);
    tokio::fs::create_dir_all(&dir).await?;
    let extension = Path::new(&file.path)
        .extension()
        .and_then(|extension| extension.to_str())
        .unwrap_or("jpg")
        .to_owned();
    let path = context
        .paths
        .reserve(&dir, &face_stem(settings, card, face), &extension, settings.overwrite);
    tokio::fs::rename(&file.path, &path).await?;
    Ok(SavedFile {
        path: path.to_string_lossy().into_owned(),
        face: face.name.clone(),
        face_index: face.index as u32,
        artist: face.artist.clone(),
        // A half's picture that turned out to be the whole card's is a half no more.
        split_half: face.is_split_half(),
        illustration: face.illustration_id().map(str::to_owned),
        ..file
    })
}

/// Whether the user found a copy of `face`'s art before.
fn has_found_by_hand(face: &FacePlan, context: &Context<'_>) -> bool {
    let (Some(history), Some(art)) = (context.history, face.illustration.as_deref()) else {
        return false;
    };
    history.found_by_hand(art).ok().flatten().is_some()
}

/// Saves a face's art from where the user found it before, if they did and
/// it's still the copy they saved: checked again, since anything could be at
/// that address now. Gone from there, or changed, it's forgotten.
async fn found_by_hand(
    card: &Card,
    face: &FacePlan,
    context: &Context<'_>,
    errors: &mut Vec<String>,
) -> Option<SavedFile> {
    if context.settings.sources == SourceMode::ScryfallOnly {
        return None;
    }
    let history = context.history?;
    let art = face.illustration.as_deref()?;
    let found = history.found_by_hand(art).ok().flatten()?;
    // The size the copy had when the user saved it, and where they started looking for it.
    let copy = history
        .found_copies(art)
        .unwrap_or_default()
        .into_iter()
        .find(|(_, copy)| copy.url == found.url)
        .map(|(_, copy)| copy);
    let accepted = copy.as_ref().and_then(|copy| copy.size);
    let was_whole_card = copy.as_ref().is_some_and(|copy| copy.whole_card);
    let site = copy.and_then(|copy| copy.site).as_deref().and_then(Site::from_key);

    let saved = async {
        let dir = face_dir(&context.output_dir, context.settings, ArtSource::Web, face);
        tokio::fs::create_dir_all(&dir).await?;
        let temp = TempFile::beside(&dir);
        let copy = FoundCopyAt {
            url: &found.url,
            page: found.page.as_deref(),
            accepted,
            whole_card: was_whole_card,
        };
        let (kind, whole_card) = match refetch_found_copy(context.http, card, face, copy, temp.path()).await? {
            Refetched::Ready { kind, whole_card } => (kind, whole_card),
            other => return Ok(Err(other)),
        };
        let stem = face_stem(context.settings, card, face);
        let path = context
            .paths
            .reserve(&dir, &stem, kind.extension(), context.settings.overwrite);
        place(temp, kind, &path, card, face, ArtSource::Web, Some(&found.url))
            .await
            .map(|file| Ok(SavedFile { whole_card, ..file }))
    };
    match saved.await {
        Ok(Ok(file)) => Some(SavedFile {
            page: found.page,
            site,
            ..file
        }),
        Ok(Err(not_saved)) => {
            let _ = history.forget_found_by_hand(art);
            if not_saved == Refetched::Changed {
                errors.push(format!(
                    "The image you found at {} isn't the one you saved any more",
                    found.url
                ));
            }
            None
        }
        Err(error) => {
            errors.push(format!("The image you found: {error}"));
            None
        }
    }
}

/// Gathers the tokens and emblems a run's cards make, as each planned job's
/// cards become known.
struct Scout {
    state: Mutex<ScoutState>,
    /// Told once every planned job's cards are known.
    all_known: Notify,
}

struct ScoutState {
    /// Planned jobs whose cards aren't known yet.
    pending: usize,
    /// The Scryfall id of every card the run's jobs are of.
    cards: HashSet<String>,
    /// The tokens those cards make, each printing once by its Scryfall id,
    /// with where it's first named: by which job, and where in its parts.
    tokens: HashMap<String, ((u32, usize), RelatedPart)>,
}

impl Scout {
    fn new(jobs: usize) -> Self {
        Self {
            state: Mutex::new(ScoutState {
                pending: jobs,
                cards: HashSet::new(),
                tokens: HashMap::new(),
            }),
            all_known: Notify::new(),
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, ScoutState> {
        self.state.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    /// Notes the cards job `job` is of: none, for one whose cards weren't
    /// found. Once every planned job's are known, the tokens added after them
    /// — which name themselves, and the cards that make them — are passed over.
    fn found(&self, job: u32, cards: &[Card]) {
        let mut state = self.lock();
        if state.pending == 0 {
            return;
        }
        let parts = cards.iter().flat_map(Card::related_tokens).enumerate();
        for (index, part) in parts {
            let named = (job, index);
            state
                .tokens
                .entry(part.id.to_lowercase())
                .and_modify(|(first, _)| *first = (*first).min(named))
                .or_insert_with(|| (named, part.clone()));
        }
        state.cards.extend(cards.iter().map(|card| card.id.to_lowercase()));
        state.pending -= 1;
        if state.pending == 0 {
            // Kept for `tokens` if it isn't waiting yet.
            self.all_known.notify_one();
        }
    }

    /// Once every planned job's cards are known, the tokens they make that
    /// the run doesn't have already, in the order the jobs name them.
    async fn tokens(&self) -> Vec<RelatedPart> {
        let pending = self.lock().pending;
        if pending > 0 {
            self.all_known.notified().await;
        }
        let state = self.lock();
        let mut tokens: Vec<_> = state
            .tokens
            .iter()
            .filter(|(id, _)| !state.cards.contains(*id))
            .map(|(_, token)| token)
            .collect();
        tokens.sort_by_key(|(named, _)| *named);
        tokens.into_iter().map(|(_, part)| part.clone()).collect()
    }
}

/// The printings `parts` name: from the card data, and Scryfall for the rest.
/// One neither has is left out.
async fn look_up_tokens(http: &Http, db: Option<&CardDb>, parts: &[RelatedPart]) -> Vec<Card> {
    let mut found: Vec<Option<Card>> = parts
        .iter()
        .map(|part| db.and_then(|db| db.by_id(&part.id).ok().flatten()))
        .collect();
    let missing: Vec<usize> = (0..parts.len()).filter(|&index| found[index].is_none()).collect();
    if !missing.is_empty() {
        let ids: Vec<Identifier> = missing
            .iter()
            .map(|&index| Identifier::Id {
                id: parts[index].id.clone(),
            })
            .collect();
        for (index, card) in missing.into_iter().zip(scryfall::collection(http, &ids).await) {
            found[index] = card;
        }
    }
    found.into_iter().flatten().collect()
}

/// Where a card's MTGPics art is: remembered from an earlier run, or found by
/// searching MTGPics, which happens at most once per card.
struct MtgpicsArts<'r> {
    remembered: Option<&'r Remembered>,
    /// The search's result per face, once it has run; `Err` if it failed.
    found: Option<std::result::Result<Vec<Option<MtgpicsArt>>, ()>>,
}

enum FromMtgpics {
    /// Saved, from this address. Boxed: a saved file is far larger than the rest.
    Saved(Box<SavedFile>, String),
    /// MTGPics has no art for the face.
    None,
    /// MTGPics couldn't be asked, or its image couldn't be saved.
    Failed,
}

/// Saves a face's art from MTGPics: from where it was found before, if it's
/// still there, otherwise from where a search finds it now.
async fn mtgpics_art(
    card: &Card,
    (index, face): (usize, &FacePlan),
    faces: usize,
    arts: &mut MtgpicsArts<'_>,
    context: &Context<'_>,
    errors: &mut Vec<String>,
) -> FromMtgpics {
    let mut failed = false;
    let remembered = arts.remembered.and_then(|r| r.mtgpics.get(index).cloned().flatten());
    if let Some(url) = &remembered {
        match save(card, face, ArtSource::Mtgpics, url, context).await {
            Ok(Some(file)) => return FromMtgpics::Saved(Box::new(file), url.clone()),
            // Gone from there: look for it again.
            Ok(None) => {}
            Err(error) => {
                errors.push(format!("MTGPics: {error}"));
                failed = true;
            }
        }
    } else if arts.remembered.is_some_and(Remembered::missing_is_recent) {
        // MTGPics had no art for this face when it was last searched.
        return FromMtgpics::None;
    }

    if arts.found.is_none() {
        let found = mtgpics::find_arts(context.http, &context.cache, card, faces).await;
        arts.found = Some(found.map_err(|error| errors.push(format!("MTGPics: {error}"))));
    }
    let art = match &arts.found {
        Some(Ok(found)) => found.get(index).cloned().flatten(),
        _ => return FromMtgpics::Failed,
    };
    let Some(art) = art.filter(|art| Some(&art.url) != remembered.as_ref()) else {
        return if failed { FromMtgpics::Failed } else { FromMtgpics::None };
    };
    match save(card, face, ArtSource::Mtgpics, &art.url, context).await {
        Ok(Some(file)) => FromMtgpics::Saved(Box::new(file), art.url),
        Ok(None) => FromMtgpics::None,
        Err(error) => {
            errors.push(format!("MTGPics: {error}"));
            FromMtgpics::Failed
        }
    }
}

/// Downloads one image into place; `None` if it isn't there.
async fn save(
    card: &Card,
    face: &FacePlan,
    source: ArtSource,
    url: &str,
    context: &Context<'_>,
) -> Result<Option<SavedFile>> {
    let settings = context.settings;
    let dir = face_dir(&context.output_dir, settings, source, face);
    tokio::fs::create_dir_all(&dir).await?;

    // Downloaded beside its final place, and only moved there whole: a run
    // cancelled mid-download leaves no half image behind.
    let temp = TempFile::beside(&dir);
    let Some(kind) = context.http.download(url, temp.path()).await? else {
        return Ok(None);
    };
    let stem = face_stem(settings, card, face);
    let path = context.paths.reserve(&dir, &stem, kind.extension(), settings.overwrite);
    let file = place(temp, kind, &path, card, face, source, Some(url)).await?;
    // Noted, so the image's size can be shown without downloading it again.
    if let (Some(history), Some(size)) = (context.history, file.size) {
        let _ = history.remember_image_size(url, size);
    }
    Ok(Some(file))
}

/// The folder a face's art from `source` goes in, inside `output_dir`.
pub(crate) fn face_dir(output_dir: &Path, settings: &Settings, source: ArtSource, face: &FacePlan) -> PathBuf {
    let mut dir = output_dir.to_path_buf();
    if settings.source_folders {
        dir.push(source.folder());
    }
    dir.extend(&face.folders);
    dir
}

/// The name a face's art is saved under, without its extension.
pub(crate) fn face_stem(settings: &Settings, card: &Card, face: &FacePlan) -> String {
    file_stem(
        &settings.naming,
        &NameParts {
            name: &face.name,
            artist: &face.artist,
            set: &card.set.to_uppercase(),
            number: &card.collector_number,
        },
    )
}

/// Moves a downloaded image to `path`, in the same folder, and says what it
/// is, and that it was downloaded from `url`.
pub(crate) async fn place(
    temp: TempFile,
    kind: ImageKind,
    path: &Path,
    card: &Card,
    face: &FacePlan,
    source: ArtSource,
    url: Option<&str>,
) -> Result<SavedFile> {
    let size = image_size(temp.path(), kind);
    tokio::fs::rename(temp.path(), path).await?;
    temp.keep();
    Ok(SavedFile {
        path: path.to_string_lossy().into_owned(),
        face: face.name.clone(),
        face_index: face.index as u32,
        source,
        set: card.set.to_uppercase(),
        number: card.collector_number.clone(),
        artist: face.artist.clone(),
        size,
        page: None,
        site: None,
        split_half: face.is_split_half(),
        whole_card: false,
        url: url.map(str::to_owned),
        illustration: face.illustration_id().map(str::to_owned),
    })
}

/// Numbers every temporary file this process makes, so no two share a name:
/// a run's, and a save the user asks for while one runs.
static TEMP_IDS: AtomicU64 = AtomicU64::new(0);

/// A number no other temporary file in this process has.
pub(crate) fn next_temp_id() -> u64 {
    TEMP_IDS.fetch_add(1, Ordering::Relaxed)
}

/// A partly downloaded file, deleted when dropped unless kept.
pub(crate) struct TempFile(Option<PathBuf>);

impl TempFile {
    /// A hidden file in `dir`, named so no other download in this process,
    /// or any other, takes the same name.
    pub(crate) fn beside(dir: &Path) -> Self {
        Self(Some(dir.join(format!(
            ".download-{}-{}.part",
            std::process::id(),
            next_temp_id()
        ))))
    }

    pub(crate) fn path(&self) -> &Path {
        self.0.as_deref().expect("not yet kept")
    }

    pub(crate) fn keep(mut self) {
        self.0 = None;
    }
}

impl Drop for TempFile {
    fn drop(&mut self) {
        if let Some(path) = self.0.take() {
            let _ = std::fs::remove_file(path);
        }
    }
}

/// Hands out file paths, so two jobs in one run can't both claim a name.
#[derive(Default)]
pub(crate) struct PathReserver {
    taken: Mutex<HashSet<PathBuf>>,
}

impl PathReserver {
    /// `dir/stem.ext`, or with `overwrite` off, the first of `stem (1).ext`,
    /// `stem (2).ext`… that's neither on disk nor handed out already.
    pub(crate) fn reserve(&self, dir: &Path, stem: &str, extension: &str, overwrite: bool) -> PathBuf {
        let mut taken = self.taken.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        let first = dir.join(format!("{stem}.{extension}"));
        if overwrite {
            taken.insert(first.clone());
            return first;
        }
        let mut path = first;
        let mut n = 0;
        while taken.contains(&path) || path.exists() {
            n += 1;
            path = dir.join(format!("{stem} ({n}).{extension}"));
        }
        taken.insert(path.clone());
        path
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_paths_when_not_overwriting() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("Karn.png"), b"").unwrap();
        let reserver = PathReserver::default();
        let name = |p: PathBuf| p.file_name().unwrap().to_string_lossy().into_owned();
        // Any extension, unlike the original's `.jpg`-only numbering.
        assert_eq!(name(reserver.reserve(dir.path(), "Karn", "png", false)), "Karn (1).png");
        assert_eq!(name(reserver.reserve(dir.path(), "Karn", "png", false)), "Karn (2).png");
        assert_eq!(name(reserver.reserve(dir.path(), "Karn", "jpg", false)), "Karn.jpg");
        assert_eq!(name(reserver.reserve(dir.path(), "Karn", "png", true)), "Karn.png");
    }
}
