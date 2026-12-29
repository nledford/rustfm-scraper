use std::collections::HashMap;
use std::fmt;

use anyhow::Result;
use async_trait::async_trait;

use crate::application::export::ExportItem;

/// Stable description of a destination used by the export engine and ledger.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DestinationDescriptor {
    pub id: String,
    pub display_name: String,
    /// Non-secret namespace for ledger rows; for example, an account handle or URL origin.
    pub account_key: String,
    pub batch_size: usize,
    pub public: bool,
}

/// Context supplied once per export run.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DestinationRunContext {
    pub run_id: i64,
    pub account_name: String,
    pub started_at: i64,
    pub dry_run: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ExportItemFailure {
    pub source_id: i64,
    pub code: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct BatchReceipt {
    pub accepted: Vec<i64>,
    pub remote_keys: HashMap<i64, String>,
    pub failures: Vec<ExportItemFailure>,
}

/// A destination-specific failure. Adapters own transport retries; this type
/// reports the final failure to the application engine.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DestinationError {
    pub code: String,
    pub message: String,
    pub retryable: bool,
}

impl DestinationError {
    pub fn new(code: impl Into<String>, message: impl Into<String>, retryable: bool) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
            retryable,
        }
    }
}

impl fmt::Display for DestinationError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for DestinationError {}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExportStatus {
    Succeeded,
    Partial,
    Failed,
}

impl ExportStatus {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Succeeded => "succeeded",
            Self::Partial => "partial",
            Self::Failed => "failed",
        }
    }
}

/// Boundary implemented by destination adapters such as Koito and teal.fm.
#[async_trait(?Send)]
pub trait Destination: Send + Sync {
    fn descriptor(&self) -> DestinationDescriptor;

    async fn begin(&self, context: &DestinationRunContext) -> Result<()>;

    async fn write_batch(&self, items: &[ExportItem]) -> Result<BatchReceipt, DestinationError>;

    async fn finish(&self, context: &DestinationRunContext, status: ExportStatus) -> Result<()>;
}
