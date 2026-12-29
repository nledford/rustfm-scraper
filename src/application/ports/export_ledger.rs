use std::collections::HashSet;

use anyhow::Result;
use async_trait::async_trait;

use crate::application::ports::destination::ExportStatus;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExportRunStart {
    pub destination: String,
    pub destination_account: String,
    pub mode: String,
    pub from: Option<i64>,
    pub to: Option<i64>,
    pub started_at: i64,
    pub app_version: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExportRunFinish {
    pub status: ExportStatus,
    pub finished_at: i64,
    pub items_seen: usize,
    pub items_sent: usize,
    pub items_skipped: usize,
    pub items_failed: usize,
    pub error_code: Option<String>,
}

/// Durable checkpoint and item state for outbound destination exports.
#[async_trait(?Send)]
pub trait ExportLedger: Send + Sync {
    async fn begin_run(&self, start: &ExportRunStart) -> Result<i64>;

    async fn finish_run(&self, run_id: i64, finish: &ExportRunFinish) -> Result<()>;

    async fn reset_destination(&self, destination: &str, account: &str) -> Result<()>;

    async fn completed_source_ids(&self, destination: &str, account: &str) -> Result<HashSet<i64>>;

    async fn record_sent(
        &self,
        run_id: i64,
        destination: &str,
        account: &str,
        source_id: i64,
        remote_key: Option<&str>,
        updated_at: i64,
    ) -> Result<()>;

    async fn record_failed(
        &self,
        run_id: i64,
        destination: &str,
        account: &str,
        source_id: i64,
        error_code: &str,
        updated_at: i64,
    ) -> Result<()>;
}
