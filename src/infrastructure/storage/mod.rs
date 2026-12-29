//! File and SQLite adapters implementing [`ScrobbleStore`].

pub mod csv;
pub mod json;
pub mod record;
pub mod sqlite;

use std::path::PathBuf;

use anyhow::Result;
use async_trait::async_trait;

use crate::application::config::StorageFormat;
use crate::application::ports::{ScrobbleStore, StorageKind};
use crate::domain::{History, Scrobble};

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

    async fn ensure_ready(&self, username: &str) -> Result<()> {
        match self {
            Self::Csv(store) => store.ensure_ready(username).await,
            Self::Json(store) => store.ensure_ready(username).await,
            Self::Sqlite(store) => store.ensure_ready(username).await,
        }
    }

    async fn load(&self, username: &str) -> Result<Option<History>> {
        match self {
            Self::Csv(store) => store.load(username).await,
            Self::Json(store) => store.load(username).await,
            Self::Sqlite(store) => store.load(username).await,
        }
    }

    async fn save(&self, username: &str, history: &History) -> Result<i32> {
        match self {
            Self::Csv(store) => store.save(username, history).await,
            Self::Json(store) => store.save(username, history).await,
            Self::Sqlite(store) => store.save(username, history).await,
        }
    }

    async fn append(
        &self,
        username: &str,
        history: &mut History,
        new_scrobbles: &[Scrobble],
    ) -> Result<i32> {
        match self {
            Self::Csv(store) => store.append(username, history, new_scrobbles).await,
            Self::Json(store) => store.append(username, history, new_scrobbles).await,
            Self::Sqlite(store) => store.append(username, history, new_scrobbles).await,
        }
    }

    async fn most_recent(&self, username: &str) -> Result<Option<i64>> {
        match self {
            Self::Csv(store) => store.most_recent(username).await,
            Self::Json(store) => store.most_recent(username).await,
            Self::Sqlite(store) => store.most_recent(username).await,
        }
    }
}
