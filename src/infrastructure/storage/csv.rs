use std::io::BufWriter;
use std::path::PathBuf;

use anyhow::{Context, Result};
use async_trait::async_trait;

use crate::application::ports::{
    AppendResult, FetchRunFinish, FetchRunStart, ScrobbleStore, StorageKind,
};
use crate::domain::{History, Scrobble, UserProfile};
use crate::infrastructure::fs::write_atomic;
use crate::infrastructure::storage::record::{
    EXPORT_SCHEMA_VERSION, ScrobbleRecord, write_attribution_notice,
};

const EXPORT_HEADERS: [&str; 15] = [
    "schema_version",
    "timestamp_utc",
    "title",
    "artist",
    "album",
    "track_mbid",
    "artist_mbid",
    "album_mbid",
    "track_url",
    "artist_url",
    "album_url",
    "track_loved",
    "track_loved_observed_at_utc",
    "source",
    "fetched_at_utc",
];

/// Stores scrobbles as a versioned CSV export under a data directory.
pub struct CsvStore {
    data_dir: PathBuf,
}

impl CsvStore {
    pub fn new(data_dir: impl Into<PathBuf>) -> Self {
        Self {
            data_dir: data_dir.into(),
        }
    }

    pub fn path(&self) -> PathBuf {
        self.data_dir.join("rustfm-scraper.csv")
    }

    fn write_csv(&self, history: &History) -> Result<()> {
        write_atomic(&self.path(), |file| {
            let mut writer = csv::WriterBuilder::new()
                .has_headers(false)
                .from_writer(BufWriter::new(file));
            writer.write_record(EXPORT_HEADERS)?;
            for scrobble in history {
                writer.serialize(ScrobbleRecord::from_scrobble(scrobble)?)?;
            }
            writer.flush().context("Error flushing csv writer")?;
            Ok(())
        })?;
        write_attribution_notice(&self.data_dir)
    }
}

#[async_trait(?Send)]
impl ScrobbleStore for CsvStore {
    fn kind(&self) -> StorageKind {
        StorageKind::File
    }

    async fn ensure_ready(&self) -> Result<()> {
        Ok(())
    }

    async fn reconcile_profile(&self, _profile: &UserProfile, _observed_at: i64) -> Result<()> {
        Ok(())
    }

    async fn load(&self) -> Result<Option<History>> {
        let path = self.path();
        if !path.exists() {
            return Ok(None);
        }

        let mut reader = csv::ReaderBuilder::new()
            .has_headers(true)
            .from_path(path)
            .context("Error creating csv reader")?;
        let headers = reader
            .headers()
            .context("Error reading csv header")?
            .clone();
        let actual = headers.iter().collect::<Vec<_>>();
        if actual.as_slice() != EXPORT_HEADERS {
            anyhow::bail!("invalid CSV export header: expected {EXPORT_HEADERS:?}, got {actual:?}");
        }
        let records = reader
            .deserialize::<ScrobbleRecord>()
            .collect::<std::result::Result<Vec<_>, _>>()?;
        if records.is_empty() {
            return Ok(None);
        }
        for record in &records {
            if record.schema_version != EXPORT_SCHEMA_VERSION {
                anyhow::bail!(
                    "unsupported export schema version {} (expected {})",
                    record.schema_version,
                    EXPORT_SCHEMA_VERSION
                );
            }
        }
        let scrobbles = records
            .into_iter()
            .map(ScrobbleRecord::into_scrobble)
            .collect::<Result<Vec<_>>>()?;
        Ok(Some(History::new(scrobbles)))
    }

    async fn save(&self, history: &History, _fetch_id: Option<i64>) -> Result<i32> {
        self.write_csv(history)?;
        Ok(history.total_saved_scrobbles())
    }

    async fn append(
        &self,
        new_scrobbles: &[Scrobble],
        _fetch_id: Option<i64>,
    ) -> Result<AppendResult> {
        let mut history = self.load().await?.unwrap_or_default();
        let before = history.len();
        history.append(new_scrobbles.iter().cloned());
        let total = self.save(&history, None).await?;
        Ok(AppendResult {
            added: history.len().saturating_sub(before),
            total,
        })
    }

    async fn most_recent(&self) -> Result<Option<i64>> {
        Ok(self
            .load()
            .await?
            .and_then(|history| history.most_recent().map(|s| s.timestamp_utc())))
    }

    async fn begin_fetch_run(&self, _start: &FetchRunStart) -> Result<i64> {
        Ok(0)
    }

    async fn finish_fetch_run(&self, _run_id: i64, _finish: &FetchRunFinish) -> Result<()> {
        Ok(())
    }
}
