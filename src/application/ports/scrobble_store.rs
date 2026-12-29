use anyhow::Result;
use async_trait::async_trait;

use crate::domain::{History, Scrobble};

/// Persists a user's scrobble history in a storage format.
#[async_trait]
pub trait ScrobbleStore: Send + Sync {
    /// Loads the saved history, or `None` when no history exists yet.
    async fn load(&self, username: &str) -> Result<Option<History>>;

    /// Replaces the saved history with `history`.
    async fn save(&self, username: &str, history: &History) -> Result<i32>;

    /// Appends `new_scrobbles` to the saved history and returns the new total.
    async fn append(
        &self,
        username: &str,
        history: &mut History,
        new_scrobbles: &[Scrobble],
    ) -> Result<i32>;

    /// Returns the most recent saved timestamp, if a history exists.
    async fn most_recent(&self, username: &str) -> Result<Option<i64>>;
}
