//! The one HTTP client every request goes through: rate limits, retries, and the
//! User-Agent all live here, so no caller can skip them.

use std::{
    collections::HashMap,
    path::Path,
    sync::{Arc, Mutex as StdMutex, MutexGuard},
    time::Duration,
};

use futures::StreamExt;
use reqwest::{header, redirect, Client, RequestBuilder, Response, StatusCode, Url};
use serde::{de::DeserializeOwned, Serialize};
use tokio::{
    io::AsyncWriteExt,
    sync::Mutex,
    time::{sleep, sleep_until, Instant},
};

use crate::{
    imagesize::{image_size_of, ImageSize},
    Error, Result,
};

pub const USER_AGENT: &str = concat!(
    "MTGArtSeeker/",
    env!("CARGO_PKG_VERSION"),
    " (+https://github.com/AModSoul/MTG-Art-Seeker)"
);

/// Where each service lives. Tests point these at a local mock server.
#[derive(Debug, Clone)]
pub struct Endpoints {
    pub scryfall_api: String,
    pub mtgpics: String,
    pub edhrec: String,
    /// MTGJSON's files, for the precon decks.
    pub mtgjson: String,
    /// TCGplayer's product pictures, for the boxes precons come in.
    pub box_images: String,
    /// CardTrader's product pages and pictures, for the boxes TCGplayer has no picture of.
    pub cardtrader: String,
    /// Secret Lair's store, whose pages name each drop's product shot.
    pub secret_lair: String,
    /// Where the store keeps its product shots.
    pub secret_lair_images: String,
    /// The list of where each drop's product shot is, kept up to date daily on this
    /// repository's `data` branch.
    pub secret_lair_list: String,
    /// Danbooru's all-ages site, whose API is Danbooru's.
    pub danbooru: String,
    /// The whole of Danbooru, for a user who allows what isn't safe for work.
    pub danbooru_nsfw: String,
    pub safebooru: String,
    pub wallhaven: String,
    /// DeviantArt's feeds.
    pub deviantart: String,
    pub bluesky: String,
    /// Brave's search API, for a web image search with the user's own key.
    pub brave: String,
}

impl Default for Endpoints {
    fn default() -> Self {
        Self {
            scryfall_api: "https://api.scryfall.com".into(),
            mtgpics: "https://www.mtgpics.com".into(),
            edhrec: "https://json.edhrec.com".into(),
            mtgjson: "https://mtgjson.com/api/v5".into(),
            box_images: "https://tcgplayer-cdn.tcgplayer.com".into(),
            cardtrader: "https://www.cardtrader.com".into(),
            secret_lair: "https://secretlair.wizards.com".into(),
            secret_lair_images: "https://cdn-prod.scalefast.com".into(),
            secret_lair_list: "https://raw.githubusercontent.com/AModSoul/MTG-Art-Seeker/data/secret-lair.json".into(),
            danbooru: "https://safebooru.donmai.us".into(),
            danbooru_nsfw: "https://danbooru.donmai.us".into(),
            safebooru: "https://safebooru.org".into(),
            wallhaven: "https://wallhaven.cc".into(),
            deviantart: "https://backend.deviantart.com".into(),
            // `public.api.bsky.app`, which the docs name, refuses searches.
            bluesky: "https://api.bsky.app".into(),
            brave: "https://api.search.brave.com".into(),
        }
    }
}

#[derive(Debug, Clone)]
pub struct HttpConfig {
    pub endpoints: Endpoints,
    /// Tries per request, the first included, for timeouts, dropped
    /// connections, 5xx responses and 429s.
    pub max_attempts: u32,
    /// The wait before the first retry; it doubles each time after that.
    pub retry_delay: Duration,
    /// How long to hold back after a 429 that doesn't say how long
    /// (Scryfall locks a client out for 30 s).
    pub rate_limited_wait: Duration,
    /// The gap between two MTGPics requests.
    pub mtgpics_spacing: Duration,
    /// The gap between two CardTrader requests.
    pub cardtrader_spacing: Duration,
    /// The gap between two requests to Secret Lair's store.
    pub secret_lair_spacing: Duration,
    /// The gap between two searches of one site for a themed deck's art; see
    /// [`Http::search`].
    pub search_spacing: Duration,
}

impl Default for HttpConfig {
    fn default() -> Self {
        Self {
            endpoints: Endpoints::default(),
            max_attempts: 3,
            retry_delay: Duration::from_secs(1),
            rate_limited_wait: Duration::from_secs(30),
            mtgpics_spacing: Duration::from_millis(100),
            cardtrader_spacing: Duration::from_millis(250),
            secret_lair_spacing: Duration::from_millis(250),
            // Wallhaven, the strictest that says, allows 45 a minute.
            search_spacing: Duration::from_millis(1400),
        }
    }
}

/// Scryfall's published limits, as the gap between two calls to one endpoint
/// (<https://scryfall.com/docs/api/rate-limits>).
const SCRYFALL_SLOW_ENDPOINTS: [&str; 4] = ["/cards/search", "/cards/named", "/cards/random", "/cards/collection"];
const SCRYFALL_SLOW_SPACING: Duration = Duration::from_millis(500);
/// Every other Scryfall endpoint's limit, and the floor between any two calls.
const SCRYFALL_SPACING: Duration = Duration::from_millis(100);

/// How long a large download, such as Scryfall's card data, has to finish.
const LARGE_FILE_TIMEOUT: Duration = Duration::from_secs(30 * 60);

/// How long a search has to answer: a row waits for every site's.
const SEARCH_TIMEOUT: Duration = Duration::from_secs(20);

/// The longest `Retry-After` honoured, so a bad header can't stall a run.
const MAX_RETRY_AFTER: Duration = Duration::from_secs(120);

pub struct Http {
    client: Client,
    /// Follows no redirects, so a key in a header can't end up somewhere else.
    keyed: Client,
    config: HttpConfig,
    scryfall_authority: Option<String>,
    scryfall: Limiter,
    /// MTGPics, CardTrader and Secret Lair's store, each with a gap of its own.
    spaced: Vec<Spaced>,
    /// The sites [`Http::search`] has searched, by authority: the user names some
    /// of them, so they aren't known beforehand.
    searched: StdMutex<HashMap<String, Arc<Searched>>>,
}

/// A site [`Http::search`] has searched.
struct Searched {
    limiter: Limiter,
    /// When it last refused, and how.
    refused: StdMutex<Option<(Instant, StatusCode)>>,
}

impl Searched {
    fn refused(&self) -> MutexGuard<'_, Option<(Instant, StatusCode)>> {
        self.refused.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }
}

/// Whether `status` is a site saying no, rather than failing or not
/// understanding.
pub(crate) fn is_refusal(status: u16) -> bool {
    matches!(status, 401 | 403 | 429)
}

/// A host whose requests wait a gap after each other.
struct Spaced {
    authority: Option<String>,
    limiter: Limiter,
    spacing: Duration,
}

/// Which limiter, if any, a request waits on.
enum Gate<'a> {
    Scryfall {
        endpoint: String,
        spacing: Duration,
    },
    Spaced(&'a Spaced),
    /// One at a time, and never waiting on a refusal.
    Searched(&'a Searched),
    /// Never waiting at all.
    Preview,
    Open,
}

impl Http {
    pub fn new(config: HttpConfig) -> Result<Self> {
        let client = || {
            Client::builder()
                .user_agent(USER_AGENT)
                .connect_timeout(Duration::from_secs(10))
                .timeout(Duration::from_secs(90))
        };
        let endpoints = &config.endpoints;
        let spaced = [
            (&endpoints.mtgpics, config.mtgpics_spacing),
            (&endpoints.cardtrader, config.cardtrader_spacing),
            (&endpoints.secret_lair, config.secret_lair_spacing),
        ]
        .into_iter()
        .map(|(base, spacing)| Spaced {
            authority: authority(base),
            limiter: Limiter::new(spacing),
            spacing,
        })
        .collect();
        Ok(Self {
            client: client().build()?,
            keyed: client().redirect(redirect::Policy::none()).build()?,
            scryfall_authority: authority(&endpoints.scryfall_api),
            scryfall: Limiter::new(SCRYFALL_SPACING),
            spaced,
            searched: StdMutex::default(),
            config,
        })
    }

    pub fn endpoints(&self) -> &Endpoints {
        &self.config.endpoints
    }

    /// GETs a URL. The response is returned whatever its status.
    pub async fn get(&self, url: &str) -> Result<Response> {
        self.send(url, |client| client.get(url)).await
    }

    /// POSTs a JSON body. The response is returned whatever its status.
    pub async fn post_json<T: Serialize + ?Sized>(&self, url: &str, body: &T) -> Result<Response> {
        self.send(url, |client| client.post(url).json(body)).await
    }

    /// GETs and decodes JSON; `None` for a 404.
    pub async fn get_json<T: DeserializeOwned>(&self, url: &str) -> Result<Option<T>> {
        match ok_or_missing(url, self.get(url).await?).await? {
            Some(response) => Ok(Some(response.json().await?)),
            None => Ok(None),
        }
    }

    /// GETs a page as text, decoded with the charset it declares; `None` for a 404.
    pub async fn get_text(&self, url: &str) -> Result<Option<String>> {
        match ok_or_missing(url, self.get(url).await?).await? {
            Some(response) => Ok(Some(response.text().await?)),
            None => Ok(None),
        }
    }

    /// GETs a search's results as text, with `header` for a site that wants a
    /// key; `None` for a 404. Each site is asked once every
    /// [`HttpConfig::search_spacing`]. One that says it's been asked too much
    /// isn't asked again: that's an error at once, for the caller to leave it
    /// alone, where a run would wait. Searches of it that were waiting their
    /// turn get the same answer, unsent.
    pub async fn search(&self, url: &str, header: Option<(&'static str, &str)>) -> Result<Option<String>> {
        let site = {
            let host = authority(url).unwrap_or_default();
            let mut searched = self.searched.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
            let site = searched.entry(host).or_insert_with(|| {
                Arc::new(Searched {
                    limiter: Limiter::new(self.config.search_spacing),
                    refused: StdMutex::default(),
                })
            });
            Arc::clone(site)
        };
        let response = self
            .send_through(&Gate::Searched(&site), url, |client| {
                let request = match header {
                    Some((name, value)) => self.keyed.get(url).header(name, value),
                    None => client.get(url),
                };
                request.timeout(SEARCH_TIMEOUT)
            })
            .await?;
        match ok_or_missing(url, response).await? {
            Some(response) => Ok(Some(response.text().await?)),
            None => Ok(None),
        }
    }

    /// GETs a response's body whole; `None` for a 404.
    pub async fn get_bytes(&self, url: &str) -> Result<Option<Vec<u8>>> {
        match ok_or_missing(url, self.get(url).await?).await? {
            Some(response) => Ok(Some(response.bytes().await?.to_vec())),
            None => Ok(None),
        }
    }

    /// Streams an image to `dest`; `None` for a 404. Fails, leaving whatever
    /// was written, if the body isn't a JPEG, PNG or WebP image.
    pub async fn download(&self, url: &str, dest: &Path) -> Result<Option<ImageKind>> {
        self.download_from(url, None, dest).await
    }

    /// [`Http::download`], saying the request comes from `page`, as a
    /// browser would: sites that guard their images against being linked
    /// from elsewhere, such as Pixiv's, refuse a request without it.
    pub async fn download_from(&self, url: &str, page: Option<&str>, dest: &Path) -> Result<Option<ImageKind>> {
        let referer = page.filter(|page| page.starts_with("https://") || page.starts_with("http://"));
        let head = self.stream_to(&self.gate(url)?, url, dest, None, referer).await?;
        head.map(|head| kind_of(url, &head)).transpose()
    }

    /// [`Http::download`] for a small picture that's only to be shown: a site
    /// that says it's been asked too much isn't waited for.
    pub async fn preview(&self, url: &str, dest: &Path) -> Result<Option<ImageKind>> {
        let head = self.stream_to(&Gate::Preview, url, dest, None, None).await?;
        head.map(|head| kind_of(url, &head)).transpose()
    }

    /// The size of the image at `url`, read from as little of it as holds
    /// its header; `None` for a 404, or if the header isn't in its first
    /// [`SIZE_PROBE_LIMIT`] bytes or can't be read.
    pub async fn image_size(&self, url: &str) -> Result<Option<ImageSize>> {
        let response = self.send(url, |client| client.get(url)).await?;
        let Some(response) = ok_or_missing(url, response).await? else {
            return Ok(None);
        };
        let mut head = Vec::new();
        let mut body = response.bytes_stream();
        while let Some(chunk) = body.next().await {
            head.extend_from_slice(&chunk?);
            if let Some(size) = image_size_of(&head) {
                // The rest isn't read: dropping the response ends it.
                return Ok(Some(size));
            }
            if head.len() >= SIZE_PROBE_LIMIT {
                break;
            }
        }
        Ok(None)
    }

    /// Streams a large file to `dest`, with longer to finish than other
    /// requests get; `false` for a 404.
    pub async fn download_file(&self, url: &str, dest: &Path) -> Result<bool> {
        Ok(self
            .stream_to(&self.gate(url)?, url, dest, Some(LARGE_FILE_TIMEOUT), None)
            .await?
            .is_some())
    }

    /// Streams a response to `dest`, returning its first few bytes; `None` for a 404.
    async fn stream_to(
        &self,
        gate: &Gate<'_>,
        url: &str,
        dest: &Path,
        timeout: Option<Duration>,
        referer: Option<&str>,
    ) -> Result<Option<Vec<u8>>> {
        let response = self
            .send_through(gate, url, |client| {
                let mut request = client.get(url);
                if let Some(timeout) = timeout {
                    request = request.timeout(timeout);
                }
                if let Some(referer) = referer {
                    request = request.header(header::REFERER, referer);
                }
                request
            })
            .await?;
        let Some(response) = ok_or_missing(url, response).await? else {
            return Ok(None);
        };
        let mut file = tokio::fs::File::create(dest).await?;
        let mut head = Vec::with_capacity(SNIFF_LEN);
        let mut body = response.bytes_stream();
        while let Some(chunk) = body.next().await {
            let chunk = chunk?;
            if head.len() < SNIFF_LEN {
                head.extend(chunk.iter().take(SNIFF_LEN - head.len()));
            }
            file.write_all(&chunk).await?;
        }
        file.flush().await?;
        Ok(Some(head))
    }

    async fn send(&self, url: &str, build: impl Fn(&Client) -> RequestBuilder) -> Result<Response> {
        self.send_through(&self.gate(url)?, url, build).await
    }

    async fn send_through(
        &self,
        gate: &Gate<'_>,
        url: &str,
        build: impl Fn(&Client) -> RequestBuilder,
    ) -> Result<Response> {
        let asked = Instant::now();
        let mut attempt = 1;
        loop {
            match gate {
                Gate::Scryfall { endpoint, spacing } => self.scryfall.wait(endpoint, *spacing).await,
                Gate::Spaced(host) => host.limiter.wait("", host.spacing).await,
                Gate::Searched(site) => {
                    site.limiter.wait("", self.config.search_spacing).await;
                    let refused = site.refused().filter(|(at, _)| *at > asked);
                    if let Some((_, status)) = refused {
                        return Err(Error::Status {
                            status: status.as_u16(),
                            url: url.to_owned(),
                            detail: None,
                        });
                    }
                }
                Gate::Preview | Gate::Open => {}
            }
            let outcome = build(&self.client).send().await;
            let retry_in = match &outcome {
                Ok(response) if is_refusal(response.status().as_u16()) && matches!(gate, Gate::Searched(_)) => {
                    if let Gate::Searched(site) = gate {
                        *site.refused() = Some((Instant::now(), response.status()));
                    }
                    None
                }
                Ok(response) if response.status() == StatusCode::TOO_MANY_REQUESTS && matches!(gate, Gate::Preview) => {
                    None
                }
                Ok(response) if response.status() == StatusCode::TOO_MANY_REQUESTS => {
                    let wait = retry_after(response).unwrap_or(self.config.rate_limited_wait);
                    // A limited host holds every queued call back, not just this
                    // one; the next `wait` above then sleeps it out.
                    match gate {
                        Gate::Scryfall { .. } => self.scryfall.pause_for(wait).await,
                        Gate::Spaced(host) => host.limiter.pause_for(wait).await,
                        Gate::Searched(_) | Gate::Preview | Gate::Open => {}
                    }
                    Some(if matches!(gate, Gate::Open) {
                        wait
                    } else {
                        Duration::ZERO
                    })
                }
                Ok(response) if response.status().is_server_error() => Some(self.backoff(attempt)),
                Ok(_) => None,
                // It would only keep the row waiting again.
                Err(error) if error.is_timeout() && matches!(gate, Gate::Searched(_)) => None,
                Err(error) if error.is_timeout() || error.is_connect() || error.is_request() => {
                    Some(self.backoff(attempt))
                }
                Err(_) => None,
            };
            match retry_in {
                Some(delay) if attempt < self.config.max_attempts => {
                    sleep(delay).await;
                    attempt += 1;
                }
                _ => return Ok(outcome?),
            }
        }
    }

    fn gate(&self, url: &str) -> Result<Gate<'_>> {
        let parsed = Url::parse(url).map_err(|e| Error::Invalid {
            url: url.to_owned(),
            reason: e.to_string(),
        })?;
        let host = url_authority(&parsed);
        if host.is_some() && host == self.scryfall_authority {
            let endpoint = parsed.path().trim_end_matches('/');
            let slow = SCRYFALL_SLOW_ENDPOINTS.contains(&endpoint);
            return Ok(Gate::Scryfall {
                endpoint: if slow { endpoint.to_owned() } else { String::new() },
                spacing: if slow { SCRYFALL_SLOW_SPACING } else { SCRYFALL_SPACING },
            });
        }
        if host.is_some() {
            if let Some(spaced) = self.spaced.iter().find(|spaced| spaced.authority == host) {
                return Ok(Gate::Spaced(spaced));
            }
        }
        Ok(Gate::Open)
    }

    fn backoff(&self, attempt: u32) -> Duration {
        self.config.retry_delay * 2u32.saturating_pow(attempt - 1)
    }
}

/// What kind of image `head`, the start of what `url` answered with, is of.
fn kind_of(url: &str, head: &[u8]) -> Result<ImageKind> {
    ImageKind::sniff(head).ok_or_else(|| Error::Invalid {
        url: url.to_owned(),
        reason: "the response is not a JPEG, PNG or WebP image".into(),
    })
}

/// The response if it succeeded, `None` for a 404 or a 410, otherwise an error
/// carrying the service's explanation when it gave one.
async fn ok_or_missing(url: &str, response: Response) -> Result<Option<Response>> {
    let status = response.status();
    if status == StatusCode::NOT_FOUND || status == StatusCode::GONE {
        return Ok(None);
    }
    if status.is_success() {
        return Ok(Some(response));
    }
    // Scryfall explains a bad query in an error object's `details`, Danbooru in
    // its `message`, and Brave an unknown key in an object inside it.
    let detail = response.json::<serde_json::Value>().await.ok().and_then(|body| {
        ["/details", "/message", "/error/detail"]
            .iter()
            .find_map(|at| body.pointer(at)?.as_str().map(str::to_owned))
    });
    Err(Error::Status {
        status: status.as_u16(),
        url: url.to_owned(),
        detail,
    })
}

fn retry_after(response: &Response) -> Option<Duration> {
    let secs: u64 = response
        .headers()
        .get(header::RETRY_AFTER)?
        .to_str()
        .ok()?
        .trim()
        .parse()
        .ok()?;
    Some(Duration::from_secs(secs).min(MAX_RETRY_AFTER))
}

fn authority(base: &str) -> Option<String> {
    Url::parse(base).ok().as_ref().and_then(url_authority)
}

fn url_authority(url: &Url) -> Option<String> {
    let host = url.host_str()?;
    Some(match url.port() {
        Some(port) => format!("{host}:{port}"),
        None => host.to_owned(),
    })
}

/// How many of a download's first bytes [`ImageKind::sniff`] needs.
const SNIFF_LEN: usize = 12;

/// How much of an image [`Http::image_size`] reads looking for its header.
/// A JPEG's metadata, which comes first, is rarely larger.
const SIZE_PROBE_LIMIT: usize = 512 * 1024;

/// The image formats a download is accepted as, told apart by their first bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageKind {
    Jpeg,
    Png,
    /// Served by many sites other than Scryfall and MTGPics; saved as it is.
    Webp,
}

impl ImageKind {
    pub fn sniff(head: &[u8]) -> Option<Self> {
        if head.starts_with(&[0xFF, 0xD8, 0xFF]) {
            Some(Self::Jpeg)
        } else if head.starts_with(&[0x89, b'P', b'N', b'G']) {
            Some(Self::Png)
        } else if head.starts_with(b"RIFF") && head.get(8..12) == Some(b"WEBP") {
            Some(Self::Webp)
        } else {
            None
        }
    }

    pub fn extension(self) -> &'static str {
        match self {
            Self::Jpeg => "jpg",
            Self::Png => "png",
            Self::Webp => "webp",
        }
    }
}

/// Spaces calls out: each key has its own gap, and no two calls on any keys go
/// out closer than `floor`.
///
/// A call books its slot before it waits. Reading the time of the last call
/// and sleeping the remainder would hand every caller that arrives together the
/// same slot. Ported from Card Anvil's `ScryfallClient`.
pub struct Limiter {
    floor: Duration,
    state: Mutex<LimiterState>,
}

#[derive(Default)]
struct LimiterState {
    /// When each key's next call may go out.
    next_by_key: HashMap<String, Instant>,
    /// Every booked send time not yet long past, ascending.
    booked: Vec<Instant>,
    /// Set by a 429: nothing goes out before this.
    paused_until: Option<Instant>,
}

impl Limiter {
    pub fn new(floor: Duration) -> Self {
        Self {
            floor,
            state: Mutex::new(LimiterState::default()),
        }
    }

    /// Books the next slot for `key`, at least `spacing` after its last one,
    /// and waits for it.
    pub async fn wait(&self, key: &str, spacing: Duration) {
        let at = {
            let mut state = self.state.lock().await;
            let now = Instant::now();
            let floor = self.floor;
            state.booked.retain(|t| *t + floor > now);
            let mut at = now.max(state.next_by_key.get(key).copied().unwrap_or(now));
            if let Some(paused) = state.paused_until {
                at = at.max(paused);
            }
            // The first gap at least `floor` clear of every other booked call.
            for t in &state.booked {
                if *t >= at + floor {
                    break;
                }
                if *t + floor > at {
                    at = *t + floor;
                }
            }
            state.next_by_key.insert(key.to_owned(), at + spacing);
            let position = state.booked.partition_point(|t| *t <= at);
            state.booked.insert(position, at);
            at
        };
        sleep_until(at).await;
    }

    /// Holds every call booked from now on back for `wait`.
    pub async fn pause_for(&self, wait: Duration) {
        let mut state = self.state.lock().await;
        let until = Instant::now() + wait;
        state.paused_until = Some(state.paused_until.map_or(until, |p| p.max(until)));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test(start_paused = true)]
    async fn spaces_one_key() {
        let limiter = Limiter::new(Duration::from_millis(100));
        let start = Instant::now();
        let mut sent = Vec::new();
        for _ in 0..3 {
            limiter.wait("/cards/search", Duration::from_millis(500)).await;
            sent.push(start.elapsed().as_millis());
        }
        assert_eq!(sent, [0, 500, 1000]);
    }

    #[tokio::test(start_paused = true)]
    async fn concurrent_callers_get_their_own_slots() {
        let limiter = Limiter::new(Duration::from_millis(100));
        let start = Instant::now();
        let waits = (0..3).map(|_| async {
            limiter.wait("", Duration::from_millis(100)).await;
            start.elapsed().as_millis()
        });
        let mut sent = futures::future::join_all(waits).await;
        sent.sort_unstable();
        assert_eq!(sent, [0, 100, 200]);
    }

    #[tokio::test(start_paused = true)]
    async fn keys_share_the_floor_but_not_each_others_queue() {
        let limiter = Limiter::new(Duration::from_millis(100));
        let start = Instant::now();
        let call = |key: &'static str, spacing: u64| {
            let limiter = &limiter;
            async move {
                limiter.wait(key, Duration::from_millis(spacing)).await;
                (key, start.elapsed().as_millis())
            }
        };
        // A burst on the slow endpoint books seconds ahead, but a call to
        // another endpoint isn't queued behind it — it only keeps `floor`
        // clear of the burst's first call.
        let sent = futures::future::join_all([
            call("/cards/search", 500),
            call("/cards/search", 500),
            call("/cards/search", 500),
            call("", 100),
        ])
        .await;
        assert_eq!(
            sent,
            [
                ("/cards/search", 0),
                ("/cards/search", 500),
                ("/cards/search", 1000),
                ("", 100)
            ]
        );
    }

    #[tokio::test(start_paused = true)]
    async fn pause_holds_everything_back() {
        let limiter = Limiter::new(Duration::from_millis(100));
        let start = Instant::now();
        limiter.pause_for(Duration::from_secs(30)).await;
        limiter.wait("", Duration::from_millis(100)).await;
        assert_eq!(start.elapsed().as_secs(), 30);
    }

    #[test]
    fn sniffs_images() {
        assert_eq!(ImageKind::sniff(&[0xFF, 0xD8, 0xFF, 0xE0]), Some(ImageKind::Jpeg));
        assert_eq!(ImageKind::sniff(b"\x89PNG\r\n\x1a\n"), Some(ImageKind::Png));
        assert_eq!(ImageKind::sniff(b"RIFF   WEBPVP8 "), Some(ImageKind::Webp));
        // A RIFF file that isn't an image: a WAV.
        assert_eq!(ImageKind::sniff(b"RIFF   WAVEfmt "), None);
        assert_eq!(ImageKind::sniff(b"RIFF"), None);
        assert_eq!(ImageKind::sniff(b"<html>"), None);
    }
}
