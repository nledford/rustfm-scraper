use std::fmt;

use anyhow::Result;
use async_trait::async_trait;

use crate::domain::{History, Scrobble, UserProfile};

/// Broad storage backend category used for presentation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StorageKind {
    File,
    Database,
}

/// Typed error returned when a fetched account does not match the stored account.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AccountMismatch {
    pub stored: Option<String>,
    pub fetched: Option<String>,
}

impl fmt::Display for AccountMismatch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "Last.fm account mismatch: stored={:?}, fetched={:?}; use a separate data directory for another account",
            self.stored, self.fetched
        )
    }
}

impl std::error::Error for AccountMismatch {}

/// Start metadata for a fetch run.
#[derive(Clone, Debug)]
pub struct FetchRunStart {
    pub source: String,
    pub started_at: i64,
    pub requested_from: Option<i64>,
    pub requested_to: Option<i64>,
    pub page_size: Option<i32>,
    pub expected_play_count: Option<i32>,
    pub app_version: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FetchStatus {
    Succeeded,
    Failed,
    Partial,
}

impl FetchStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Succeeded => "succeeded",
            Self::Failed => "failed",
            Self::Partial => "partial",
        }
    }
}

/// Finish metadata for a fetch run.
#[derive(Clone, Debug)]
pub struct FetchRunFinish {
    pub status: FetchStatus,
    pub finished_at: i64,
    pub pages_fetched: u32,
    pub reported_total: Option<i64>,
    pub reported_total_pages: Option<i64>,
    pub tracks_seen: usize,
    pub tracks_added: usize,
    pub error_code: Option<String>,
}

/// Result of an incremental append.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct AppendResult {
    pub added: usize,
    pub total: i32,
}

/// Persists the single account's scrobble history.
#[async_trait(?Send)]
pub trait ScrobbleStore: Send + Sync {
    fn kind(&self) -> StorageKind;

    /// Creates or upgrades the storage if the backend needs it.
    async fn ensure_ready(&self) -> Result<()>;

    /// Verifies/initializes the singleton account profile.
    async fn reconcile_profile(&self, profile: &UserProfile, observed_at: i64) -> Result<()>;

    /// Loads the saved history, or `None` when no history exists yet.
    async fn load(&self) -> Result<Option<History>>;

    /// Replaces the saved history with `history`.
    async fn save(&self, history: &History, fetch_id: Option<i64>) -> Result<i32>;

    /// Appends only new scrobbles to the saved history.
    async fn append(
        &self,
        new_scrobbles: &[Scrobble],
        fetch_id: Option<i64>,
    ) -> Result<AppendResult>;

    /// Returns the most recent saved timestamp, if a history exists.
    async fn most_recent(&self) -> Result<Option<i64>>;

    /// Starts a fetch run and returns its identifier.
    async fn begin_fetch_run(&self, start: &FetchRunStart) -> Result<i64>;

    /// Finishes a previously started fetch run.
    async fn finish_fetch_run(&self, run_id: i64, finish: &FetchRunFinish) -> Result<()>;
}
