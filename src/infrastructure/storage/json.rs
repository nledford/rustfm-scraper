use std::fs::File;
use std::io::{BufReader, BufWriter, Write};
use std::path::PathBuf;

use anyhow::{Context, Result, bail};
use async_trait::async_trait;
use serde::{Deserialize, Serialize};

use crate::application::ports::{
    AppendResult, FetchRunFinish, FetchRunStart, ScrobbleStore, StorageKind,
};
use crate::domain::{History, Scrobble, UserProfile};
use crate::infrastructure::fs::write_atomic;
use crate::infrastructure::storage::record::{
    EXPORT_SCHEMA_VERSION, ScrobbleRecord, write_attribution_notice,
};

#[derive(Debug, Serialize, Deserialize)]
struct ScrobbleExport {
    schema_version: u32,
    scrobbles: Vec<ScrobbleRecord>,
}

/// Stores scrobbles as a versioned JSON export envelope under a data directory.
pub struct JsonStore {
    data_dir: PathBuf,
}

impl JsonStore {
    pub fn new(data_dir: impl Into<PathBuf>) -> Self {
        Self {
            data_dir: data_dir.into(),
        }
    }

    pub fn path(&self) -> PathBuf {
        self.data_dir.join("rustfm-scraper.json")
    }

    fn save_history(&self, history: &History) -> Result<()> {
        let records = history
            .iter()
            .map(ScrobbleRecord::from_scrobble)
            .collect::<Result<Vec<_>>>()?;
        let export = ScrobbleExport {
            schema_version: EXPORT_SCHEMA_VERSION,
            scrobbles: records,
        };
        write_atomic(&self.path(), |file| {
            let mut writer = BufWriter::new(file);
            serde_json::to_writer_pretty(&mut writer, &export)?;
            writer.flush()?;
            Ok(())
        })?;
        write_attribution_notice(&self.data_dir)
    }
}

#[async_trait(?Send)]
impl ScrobbleStore for JsonStore {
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

        let file = File::open(path)?;
        let reader = BufReader::new(file);
        let export: ScrobbleExport =
            serde_json::from_reader(reader).context("Invalid JSON export")?;
        if export.schema_version != EXPORT_SCHEMA_VERSION {
            bail!(
                "unsupported export schema version {} (expected {})",
                export.schema_version,
                EXPORT_SCHEMA_VERSION
            );
        }
        for record in &export.scrobbles {
            if record.schema_version != EXPORT_SCHEMA_VERSION {
                bail!(
                    "unsupported export row schema version {} (expected {})",
                    record.schema_version,
                    EXPORT_SCHEMA_VERSION
                );
            }
        }
        if export.scrobbles.is_empty() {
            return Ok(None);
        }
        let scrobbles = export
            .scrobbles
            .into_iter()
            .map(ScrobbleRecord::into_scrobble)
            .collect::<Result<Vec<_>>>()?;
        Ok(Some(History::new(scrobbles)))
    }

    async fn save(&self, history: &History, _fetch_id: Option<i64>) -> Result<i32> {
        self.save_history(history)?;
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
