use anyhow::Result;
use async_trait::async_trait;

use crate::domain::{Scrobble, UserProfile};

/// A page set returned by a music source.
#[derive(Clone, Debug, Default)]
pub struct FetchedTracks {
    pub scrobbles: Vec<Scrobble>,
    pub pages_fetched: u32,
    pub reported_total: Option<i64>,
    pub reported_total_pages: Option<i64>,
}

/// Source of a user's Last.fm profile and recent listening history.
#[async_trait]
pub trait MusicSource: Send + Sync {
    async fn fetch_profile(&self, username: &str) -> Result<UserProfile>;

    async fn fetch_recent_tracks(
        &self,
        user: &UserProfile,
        page: i32,
        limit: i32,
        from: i64,
        to: i64,
        fetched_at_utc: i64,
    ) -> Result<FetchedTracks>;
}
