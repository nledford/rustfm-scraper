use std::time::Duration;

use anyhow::{Context, Result, anyhow};
use async_trait::async_trait;
use futures::stream::{self, StreamExt, TryStreamExt};
use reqwest::header::RETRY_AFTER;
use reqwest::{Client, Url};
use serde::de::DeserializeOwned;
use tokio::sync::Mutex;
use tokio::time::Instant;

use crate::application::ports::{FetchedTracks, MusicSource};
use crate::domain::UserProfile;
use crate::infrastructure::lastfm::dto::recent_tracks::{Attr, RecentTracksResponse, Track};
use crate::infrastructure::lastfm::dto::user::UserResponse;
use crate::infrastructure::lastfm::dto::{ApiResponse, ErrorResponse};
use crate::infrastructure::lastfm::error::LastFmApiError;
use crate::infrastructure::lastfm::mapping::{scrobble_from_track, user_profile_from_user};

const API_URL: &str = "https://ws.audioscrobbler.com/2.0/";
const PARALLEL_REQUESTS: usize = 2;
const DEFAULT_REQUEST_INTERVAL: Duration = Duration::from_millis(500);
const DEFAULT_RETRY_BASE_DELAY: Duration = Duration::from_millis(1_000);
const MAX_RETRY_DELAY: Duration = Duration::from_secs(30);
const MAX_RETRY_AFTER: Duration = Duration::from_secs(3600);
const MAX_TOTAL_PAGES: i32 = 10_000;
const DEFAULT_MAX_ATTEMPTS: usize = 5;
const USER_AGENT: &str = concat!(
    "rustfm-scraper/",
    env!("CARGO_PKG_VERSION"),
    " (+https://github.com/nledford/rustfm-scraper)"
);

/// Timing and retry configuration for [`LastFmClient`].
#[derive(Clone, Debug)]
pub struct ClientTiming {
    pub min_request_interval: Duration,
    pub retry_base_delay: Duration,
    pub max_attempts: usize,
}

impl Default for ClientTiming {
    fn default() -> Self {
        Self {
            min_request_interval: DEFAULT_REQUEST_INTERVAL,
            retry_base_delay: DEFAULT_RETRY_BASE_DELAY,
            max_attempts: DEFAULT_MAX_ATTEMPTS,
        }
    }
}

struct RateLimiter {
    interval: Duration,
    next_allowed: Mutex<Option<Instant>>,
}

impl RateLimiter {
    fn new(interval: Duration) -> Self {
        Self {
            interval,
            next_allowed: Mutex::new(None),
        }
    }

    async fn wait(&self) {
        if self.interval.is_zero() {
            return;
        }
        let mut guard = self.next_allowed.lock().await;
        let now = Instant::now();
        if let Some(next) = *guard
            && next > now
        {
            tokio::time::sleep(next - now).await;
        }
        *guard = Some(Instant::now() + self.interval);
    }

    async fn defer(&self, delay: Duration) {
        if delay.is_zero() {
            return;
        }
        let mut guard = self.next_allowed.lock().await;
        let until = Instant::now() + delay;
        if guard.is_none_or(|next| next < until) {
            *guard = Some(until);
        }
    }
}

/// Last.fm HTTP client implementing the [`MusicSource`] port.
pub struct LastFmClient {
    api_key: String,
    base_url: Url,
    http: Client,
    timing: ClientTiming,
    rate_limiter: RateLimiter,
}

impl LastFmClient {
    pub fn new(api_key: impl Into<String>) -> Result<Self> {
        Self::with_base_url(api_key, API_URL)
    }

    /// Builds a client against a custom API base URL (used by offline tests).
    pub fn with_base_url(api_key: impl Into<String>, api_url: impl Into<String>) -> Result<Self> {
        Self::with_timing(api_key, api_url, ClientTiming::default())
    }

    /// Builds a client with explicit timing/retry settings.
    pub fn with_timing(
        api_key: impl Into<String>,
        api_url: impl Into<String>,
        timing: ClientTiming,
    ) -> Result<Self> {
        let http = Client::builder()
            .timeout(Duration::from_secs(60))
            .user_agent(USER_AGENT)
            .build()?;
        let base_url = Url::parse(&api_url.into()).context("Invalid Last.fm API base URL")?;
        Ok(Self {
            api_key: api_key.into(),
            base_url,
            http,
            rate_limiter: RateLimiter::new(timing.min_request_interval),
            timing,
        })
    }

    fn api_url(&self, method: &str, user: &str, params: &[(&str, String)]) -> Result<Url> {
        let mut url = self.base_url.clone();
        {
            let mut pairs = url.query_pairs_mut();
            pairs
                .append_pair("method", method)
                .append_pair("user", user)
                .append_pair("api_key", &self.api_key)
                .append_pair("format", "json");
            for (key, value) in params {
                pairs.append_pair(key, value);
            }
        }
        Ok(url)
    }

    fn profile_url(&self, username: &str) -> Result<Url> {
        self.api_url("user.getInfo", username, &[])
    }

    fn recent_tracks_url(
        &self,
        user: &UserProfile,
        page: i32,
        limit: i32,
        from: i64,
        to: i64,
    ) -> Result<Url> {
        self.api_url(
            "user.getRecentTracks",
            &user.name,
            &[
                ("extended", "1".to_string()),
                ("page", page.to_string()),
                ("limit", limit.to_string()),
                ("from", from.to_string()),
                ("to", to.to_string()),
            ],
        )
    }

    async fn request_json<T: DeserializeOwned>(&self, url: Url, method: &str) -> Result<T> {
        let max_attempts = self.timing.max_attempts.max(1);
        for attempt in 1..=max_attempts {
            self.rate_limiter.wait().await;
            let response = match self.http.get(url.clone()).send().await {
                Ok(response) => response,
                Err(error) => {
                    let error = anyhow::Error::new(error.without_url());
                    if attempt < max_attempts {
                        self.sleep_before_retry(attempt, None).await;
                        continue;
                    }
                    return Err(error).with_context(|| format!("Last.fm {method} request failed"));
                }
            };

            let status = response.status();
            let retry_after = retry_after_delay(&response)?;
            let body = match response.bytes().await {
                Ok(body) => body,
                Err(error) => {
                    let error = anyhow::Error::new(error.without_url());
                    if attempt < max_attempts {
                        self.sleep_before_retry(attempt, retry_after).await;
                        continue;
                    }
                    return Err(error).with_context(|| format!("Last.fm {method} response failed"));
                }
            };

            if !status.is_success() {
                let retryable = status.as_u16() == 429 || status.is_server_error();
                if retryable && attempt < max_attempts {
                    self.sleep_before_retry(attempt, retry_after).await;
                    continue;
                }
                return Err(anyhow!("Last.fm {method} returned HTTP {status}"));
            }

            let parsed: ApiResponse<T> = match serde_json::from_slice(&body) {
                Ok(parsed) => parsed,
                Err(error) => {
                    return Err(anyhow!("Last.fm {method} returned invalid JSON: {error}"));
                }
            };

            match unwrap_response(parsed) {
                Ok(value) => return Ok(value),
                Err(error) => {
                    if error.is_retryable() && attempt < max_attempts {
                        self.sleep_before_retry(attempt, retry_after).await;
                        continue;
                    }
                    return Err(error.into());
                }
            }
        }
        Err(anyhow!(
            "Last.fm {method} failed after {max_attempts} attempts"
        ))
    }

    async fn sleep_before_retry(&self, attempt: usize, retry_after: Option<Duration>) {
        let delay = retry_after.unwrap_or_else(|| {
            backoff_delay(attempt, self.timing.retry_base_delay, MAX_RETRY_DELAY)
        });
        if !delay.is_zero() {
            self.rate_limiter.defer(delay).await;
            tokio::time::sleep(delay).await;
        }
    }

    async fn fetch_tracks_metadata(
        &self,
        user: &UserProfile,
        page: i32,
        limit: i32,
        from: i64,
        to: i64,
    ) -> Result<Attr> {
        let url = self.recent_tracks_url(user, page, limit, from, to)?;
        let response = self
            .request_json::<RecentTracksResponse>(url, "user.getRecentTracks")
            .await?;
        Ok(response.recent_tracks.attr)
    }

    async fn fetch_page(&self, url: Url) -> Result<Vec<Track>> {
        let response = self
            .request_json::<RecentTracksResponse>(url, "user.getRecentTracks")
            .await?;
        Ok(response.recent_tracks.tracks)
    }
}

#[async_trait]
impl MusicSource for LastFmClient {
    async fn fetch_profile(&self, username: &str) -> Result<UserProfile> {
        let url = self.profile_url(username)?;
        let response = self
            .request_json::<UserResponse>(url, "user.getInfo")
            .await?;
        user_profile_from_user(response.user)
    }

    async fn fetch_recent_tracks(
        &self,
        user: &UserProfile,
        page: i32,
        limit: i32,
        from: i64,
        to: i64,
        fetched_at_utc: i64,
    ) -> Result<FetchedTracks> {
        let metadata = self
            .fetch_tracks_metadata(user, page, limit, from, to)
            .await?;
        let reported_page = metadata.page()?;
        let reported_per_page = metadata.per_page()?;
        let total_pages = metadata.total_pages()?;
        let reported_total = metadata.total_tracks()?;
        if total_pages > MAX_TOTAL_PAGES {
            return Err(anyhow!(
                "Last.fm returned too many pages: {total_pages} exceeds {MAX_TOTAL_PAGES}"
            ));
        }
        if total_pages == 0 && reported_total > 0 {
            return Err(anyhow!(
                "Last.fm returned invalid pagination metadata: totalPages=0 with total={reported_total}"
            ));
        }
        if total_pages > 0 && reported_page == 0 {
            return Err(anyhow!(
                "Last.fm returned invalid pagination metadata: page=0 with totalPages={total_pages}"
            ));
        }
        if reported_total > 0 {
            let effective_limit = if reported_per_page > 0 {
                i64::from(reported_per_page)
            } else {
                i64::from(limit.max(1))
            };
            let expected_pages = (reported_total + effective_limit - 1) / effective_limit;
            if i64::from(total_pages) > expected_pages + 1 {
                return Err(anyhow!(
                    "Last.fm returned inconsistent pagination metadata: totalPages={total_pages}, total={reported_total}, perPage={reported_per_page}"
                ));
            }
        }

        let mut urls = Vec::with_capacity(total_pages.min(1024) as usize);
        for p in 1..=total_pages {
            urls.push(self.recent_tracks_url(user, p, limit, from, to)?);
        }

        let tracks: Vec<Track> = stream::iter(urls)
            .map(|url| async move { self.fetch_page(url).await })
            .buffer_unordered(PARALLEL_REQUESTS)
            .try_collect::<Vec<Vec<Track>>>()
            .await?
            .into_iter()
            .flatten()
            .filter(|track| !track.now_playing())
            .collect();

        let scrobbles = tracks
            .iter()
            .map(|track| scrobble_from_track(track, fetched_at_utc))
            .collect::<Result<Vec<_>>>()?;

        Ok(FetchedTracks {
            scrobbles,
            pages_fetched: total_pages as u32,
            reported_total: Some(reported_total),
            reported_total_pages: Some(i64::from(total_pages)),
        })
    }
}

fn unwrap_response<T>(response: ApiResponse<T>) -> Result<T, LastFmApiError> {
    match response {
        ApiResponse::Success(value) => Ok(value),
        ApiResponse::Failure(ErrorResponse { error, message }) => Err(LastFmApiError {
            code: error,
            message,
        }),
    }
}

fn retry_after_delay(response: &reqwest::Response) -> Result<Option<Duration>> {
    let Some(value) = response.headers().get(RETRY_AFTER) else {
        return Ok(None);
    };
    let value = match value.to_str() {
        Ok(value) => value.trim(),
        Err(_) => return Ok(None),
    };
    let delay = if let Ok(seconds) = value.parse::<u64>() {
        Duration::from_secs(seconds)
    } else if let Ok(date) = httpdate::parse_http_date(value) {
        date.duration_since(std::time::SystemTime::now())
            .unwrap_or(Duration::ZERO)
    } else {
        return Ok(None);
    };
    if delay > MAX_RETRY_AFTER {
        anyhow::bail!(
            "Last.fm Retry-After delay exceeds maximum supported wait ({}s)",
            MAX_RETRY_AFTER.as_secs()
        );
    }
    Ok(Some(delay))
}

fn backoff_delay(attempt: usize, base: Duration, max: Duration) -> Duration {
    if base.is_zero() {
        return Duration::ZERO;
    }
    let multiplier = 1_u32 << attempt.saturating_sub(1).min(16);
    let delay = base.saturating_mul(multiplier).min(max);
    let jitter_window = (delay.as_millis() as u64 / 4).max(1);
    let jitter_nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| u64::from(duration.subsec_nanos()))
        .unwrap_or(0);
    let jitter_ms = jitter_nanos % jitter_window;
    delay + Duration::from_millis(jitter_ms)
}
