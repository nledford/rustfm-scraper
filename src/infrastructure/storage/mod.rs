//! File and SQLite adapters implementing [`ScrobbleStore`].

pub mod csv;
pub(crate) mod fs;
pub mod json;
pub mod record;
pub mod sqlite;

use std::path::PathBuf;

use anyhow::Result;
use async_trait::async_trait;

use crate::application::config::StorageFormat;
use crate::application::ports::{
    AppendResult, FetchRunFinish, FetchRunStart, ScrobbleStore, StorageKind,
};
use crate::domain::{History, Scrobble, UserProfile};

pub use csv::CsvStore;
pub use json::JsonStore;
pub use record::ScrobbleRecord;
pub use sqlite::SqliteStore;

/// A typed storage backend selected from [`StorageFormat`].
pub enum Storage {
    Csv(CsvStore),
    Json(JsonStore),
    Sqlite(SqliteStore),
}

impl Storage {
    pub fn new(format: StorageFormat, data_dir: impl Into<PathBuf>) -> Self {
        let data_dir = data_dir.into();
        match format {
            StorageFormat::Csv => Self::Csv(CsvStore::new(data_dir)),
            StorageFormat::Json => Self::Json(JsonStore::new(data_dir)),
            StorageFormat::Sqlite => Self::Sqlite(SqliteStore::new(data_dir)),
        }
    }

    pub async fn close(&self) -> Result<()> {
        if let Self::Sqlite(store) = self {
            store.close().await?;
        }
        Ok(())
    }
}

#[async_trait(?Send)]
impl ScrobbleStore for Storage {
    fn kind(&self) -> StorageKind {
        match self {
            Self::Csv(store) => store.kind(),
            Self::Json(store) => store.kind(),
            Self::Sqlite(store) => store.kind(),
        }
    }

    async fn ensure_ready(&self) -> Result<()> {
        match self {
            Self::Csv(store) => store.ensure_ready().await,
            Self::Json(store) => store.ensure_ready().await,
            Self::Sqlite(store) => store.ensure_ready().await,
        }
    }

    async fn reconcile_profile(&self, profile: &UserProfile, observed_at: i64) -> Result<()> {
        match self {
            Self::Csv(store) => store.reconcile_profile(profile, observed_at).await,
            Self::Json(store) => store.reconcile_profile(profile, observed_at).await,
            Self::Sqlite(store) => store.reconcile_profile(profile, observed_at).await,
        }
    }

    async fn load(&self) -> Result<Option<History>> {
        match self {
            Self::Csv(store) => store.load().await,
            Self::Json(store) => store.load().await,
            Self::Sqlite(store) => store.load().await,
        }
    }

    async fn save(&self, history: &History, fetch_id: Option<i64>) -> Result<i32> {
        match self {
            Self::Csv(store) => store.save(history, fetch_id).await,
            Self::Json(store) => store.save(history, fetch_id).await,
            Self::Sqlite(store) => store.save(history, fetch_id).await,
        }
    }

    async fn append(
        &self,
        new_scrobbles: &[Scrobble],
        fetch_id: Option<i64>,
    ) -> Result<AppendResult> {
        match self {
            Self::Csv(store) => store.append(new_scrobbles, fetch_id).await,
            Self::Json(store) => store.append(new_scrobbles, fetch_id).await,
            Self::Sqlite(store) => store.append(new_scrobbles, fetch_id).await,
        }
    }

    async fn most_recent(&self) -> Result<Option<i64>> {
        match self {
            Self::Csv(store) => store.most_recent().await,
            Self::Json(store) => store.most_recent().await,
            Self::Sqlite(store) => store.most_recent().await,
        }
    }

    async fn begin_fetch_run(&self, start: &FetchRunStart) -> Result<i64> {
        match self {
            Self::Csv(store) => store.begin_fetch_run(start).await,
            Self::Json(store) => store.begin_fetch_run(start).await,
            Self::Sqlite(store) => store.begin_fetch_run(start).await,
        }
    }

    async fn finish_fetch_run(&self, run_id: i64, finish: &FetchRunFinish) -> Result<()> {
        match self {
            Self::Csv(store) => store.finish_fetch_run(run_id, finish).await,
            Self::Json(store) => store.finish_fetch_run(run_id, finish).await,
            Self::Sqlite(store) => store.finish_fetch_run(run_id, finish).await,
        }
    }
}
