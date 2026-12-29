use anyhow::Result;
use async_trait::async_trait;

use crate::application::export::{ExportCursor, ExportFilter, ExportPage};

/// Cursor-paged source of local listening history for outbound export.
#[async_trait(?Send)]
pub trait ExportHistorySource: Send + Sync {
    async fn ensure_ready(&self) -> Result<()>;

    /// Returns the configured account's display name, when one is stored.
    async fn account_name(&self) -> Result<Option<String>>;

    async fn page(
        &self,
        after: Option<&ExportCursor>,
        filter: &ExportFilter,
        limit: usize,
    ) -> Result<ExportPage>;
}
