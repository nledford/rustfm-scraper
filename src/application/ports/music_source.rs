use anyhow::Result;
use async_trait::async_trait;

use crate::domain::{Scrobble, UserProfile};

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
    ) -> Result<Vec<Scrobble>>;
}
