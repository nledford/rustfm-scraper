use std::time::Duration;

use anyhow::{Context, Result, anyhow};
use async_trait::async_trait;
use futures::stream::{self, StreamExt, TryStreamExt};
use reqwest::Client;

use crate::application::ports::{FetchedTracks, MusicSource};
use crate::domain::UserProfile;
use crate::infrastructure::lastfm::dto::recent_tracks::{Attr, RecentTracksResponse, Track};
use crate::infrastructure::lastfm::dto::user::UserResponse;
use crate::infrastructure::lastfm::dto::{ApiResponse, ErrorResponse};
use crate::infrastructure::lastfm::mapping::{scrobble_from_track, user_profile_from_user};

const API_URL: &str = "https://ws.audioscrobbler.com/2.0/";
const PARALLEL_REQUESTS: usize = 50;
const MAX_RETRIES: usize = 5;
const REQUEST_TIMEOUT: Duration = Duration::from_secs(60);

/// Last.fm HTTP client implementing the [`MusicSource`] port.
pub struct LastFmClient {
    api_key: String,
    api_url: String,
    http: Client,
}

impl LastFmClient {
    pub fn new(api_key: impl Into<String>) -> Result<Self> {
        Self::with_base_url(api_key, API_URL)
    }

    /// Builds a client against a custom API base URL (used by offline tests).
    pub fn with_base_url(api_key: impl Into<String>, api_url: impl Into<String>) -> Result<Self> {
        let http = Client::builder().timeout(REQUEST_TIMEOUT).build()?;

        Ok(Self {
            api_key: api_key.into(),
            api_url: api_url.into(),
            http,
        })
    }

    fn profile_url(&self, username: &str) -> String {
        format!(
            "{}?method={method}&user={user}&api_key={api_key}&format=json",
            self.api_url,
            method = "user.getInfo",
            user = username,
            api_key = self.api_key,
        )
    }

    fn recent_tracks_url(
        &self,
        user: &UserProfile,
        page: i32,
        limit: i32,
        from: i64,
        to: i64,
    ) -> String {
        format!(
            "{}?method={method}&user={user}&api_key={api_key}&format=json&extended=1&page={page}&limit={limit}&from={from}&to={to}",
            self.api_url,
            method = "user.getRecentTracks",
            user = user.name,
            api_key = self.api_key,
            page = page,
            limit = limit,
            from = from,
            to = to,
        )
    }

    async fn fetch_tracks_metadata(
        &self,
        user: &UserProfile,
        page: i32,
        limit: i32,
        from: i64,
        to: i64,
    ) -> Result<Attr> {
        let url = self.recent_tracks_url(user, page, limit, from, to);
        let response = self
            .http
            .get(&url)
            .send()
            .await?
            .json::<ApiResponse<RecentTracksResponse>>()
            .await?;

        let recent_tracks = unwrap_response(response)?;
        Ok(recent_tracks.recent_tracks.attr)
    }

    async fn fetch_page(&self, url: &str) -> Result<Vec<Track>> {
        let mut last_error = None;

        for _ in 0..MAX_RETRIES {
            match self.fetch_page_once(url).await {
                Ok(tracks) => return Ok(tracks),
                Err(err) => last_error = Some(err),
            }
        }

        let err = last_error.unwrap_or_else(|| anyhow!("Failed to fetch page"));
        Err(err).with_context(|| format!("Failed to fetch tracks from `{url}`"))
    }

    async fn fetch_page_once(&self, url: &str) -> Result<Vec<Track>> {
        let response = self
            .http
            .get(url)
            .send()
            .await?
            .json::<ApiResponse<RecentTracksResponse>>()
            .await?;
        let recent_tracks = unwrap_response(response)?;
        Ok(recent_tracks.recent_tracks.tracks)
    }
}

#[async_trait]
impl MusicSource for LastFmClient {
    async fn fetch_profile(&self, username: &str) -> Result<UserProfile> {
        let url = self.profile_url(username);
        let response = self
            .http
            .get(&url)
            .send()
            .await?
            .json::<ApiResponse<UserResponse>>()
            .await?;
        let user_response = unwrap_response(response)?;

        user_profile_from_user(user_response.user)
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
        let total_pages = metadata.total_pages()?;
        let reported_total = metadata.total_tracks()?;

        let urls: Vec<String> = (1..=total_pages)
            .map(|p| self.recent_tracks_url(user, p, limit, from, to))
            .collect();

        let tracks: Vec<Track> = stream::iter(urls)
            .map(|url| async move { self.fetch_page(&url).await })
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

fn unwrap_response<T>(response: ApiResponse<T>) -> Result<T> {
    match response {
        ApiResponse::Success(value) => Ok(value),
        ApiResponse::Failure(ErrorResponse { message, .. }) => Err(anyhow!("{message}")),
    }
}
