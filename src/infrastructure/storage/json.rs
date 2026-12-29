use std::fs::File;
use std::io::{BufReader, BufWriter};
use std::path::PathBuf;

use anyhow::Result;
use async_trait::async_trait;

use crate::application::ports::{ScrobbleStore, StorageKind};
use crate::domain::{History, Scrobble};
use crate::infrastructure::storage::record::ScrobbleRecord;

/// Stores scrobbles as `<username>.json` under a data directory.
pub struct JsonStore {
    data_dir: PathBuf,
}

impl JsonStore {
    pub fn new(data_dir: impl Into<PathBuf>) -> Self {
        Self {
            data_dir: data_dir.into(),
        }
    }

    pub fn path(&self, username: &str) -> PathBuf {
        self.data_dir.join(format!("{username}.json"))
    }

    fn save_history(&self, username: &str, history: &History) -> Result<()> {
        let records = history
            .iter()
            .map(ScrobbleRecord::from_scrobble)
            .collect::<Result<Vec<_>>>()?;
        let file = File::create(self.path(username))?;
        let writer = BufWriter::new(file);
        serde_json::to_writer_pretty(writer, &records)?;
        Ok(())
    }
}

#[async_trait(?Send)]
impl ScrobbleStore for JsonStore {
    fn kind(&self) -> StorageKind {
        StorageKind::File
    }

    async fn ensure_ready(&self, _username: &str) -> Result<()> {
        Ok(())
    }

    async fn load(&self, username: &str) -> Result<Option<History>> {
        let path = self.path(username);
        if !path.exists() {
            return Ok(None);
        }

        let file = File::open(path)?;
        let reader = BufReader::new(file);
        let records: Vec<ScrobbleRecord> = serde_json::from_reader(reader)?;
        let scrobbles = records
            .into_iter()
            .map(ScrobbleRecord::into_scrobble)
            .collect::<Result<Vec<_>>>()?;
        Ok(Some(History::new(scrobbles)))
    }

    async fn save(&self, username: &str, history: &History) -> Result<i32> {
        self.save_history(username, history)?;
        Ok(history.total_saved_scrobbles())
    }

    async fn append(
        &self,
        username: &str,
        history: &mut History,
        new_scrobbles: &[Scrobble],
    ) -> Result<i32> {
        history.append(new_scrobbles.iter().cloned());
        self.save(username, history).await
    }

    async fn most_recent(&self, username: &str) -> Result<Option<i64>> {
        Ok(self
            .load(username)
            .await?
            .and_then(|history| history.most_recent().map(|s| s.timestamp_utc)))
    }
}
