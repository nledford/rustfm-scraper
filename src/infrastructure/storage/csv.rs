use std::path::PathBuf;

use anyhow::{Context, Result};
use async_trait::async_trait;

use crate::application::ports::{ScrobbleStore, StorageKind};
use crate::domain::{History, Scrobble};
use crate::infrastructure::storage::record::ScrobbleRecord;

/// Stores scrobbles as `<username>.csv` under a data directory.
pub struct CsvStore {
    data_dir: PathBuf,
}

impl CsvStore {
    pub fn new(data_dir: impl Into<PathBuf>) -> Self {
        Self {
            data_dir: data_dir.into(),
        }
    }

    pub fn path(&self, username: &str) -> PathBuf {
        self.data_dir.join(format!("{username}.csv"))
    }

    fn write_csv(&self, username: &str, history: &History) -> Result<()> {
        let mut writer =
            csv::Writer::from_path(self.path(username)).context("Error creating csv writer")?;
        for scrobble in history {
            writer.serialize(ScrobbleRecord::from_scrobble(scrobble)?)?;
        }
        writer.flush().context("Error flushing csv writer")?;
        Ok(())
    }
}

#[async_trait(?Send)]
impl ScrobbleStore for CsvStore {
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

        let mut reader = csv::Reader::from_path(path).context("Error creating csv reader")?;
        let records = reader
            .deserialize::<ScrobbleRecord>()
            .collect::<std::result::Result<Vec<_>, _>>()?;
        let scrobbles = records
            .into_iter()
            .map(ScrobbleRecord::into_scrobble)
            .collect::<Result<Vec<_>>>()?;
        Ok(Some(History::new(scrobbles)))
    }

    async fn save(&self, username: &str, history: &History) -> Result<i32> {
        self.write_csv(username, history)?;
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
