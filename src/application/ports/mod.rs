//! Boundary traits implemented by infrastructure adapters.

pub mod calendar;
pub mod clock;
pub mod config_store;
pub mod credential_store;
pub mod destination;
pub mod export_ledger;
pub mod export_source;
pub mod music_source;
pub mod reporter;
pub mod scrobble_store;

pub use calendar::Calendar;
pub use clock::Clock;
pub use config_store::{ConfigLoadResult, ConfigStore};
pub use credential_store::CredentialStore;
pub use destination::{
    BatchReceipt, Destination, DestinationDescriptor, DestinationError, DestinationRunContext,
    ExportItemFailure, ExportStatus,
};
pub use export_ledger::{ExportLedger, ExportRunFinish, ExportRunStart};
pub use export_source::ExportHistorySource;
pub use music_source::{FetchedTracks, MusicSource};
pub use reporter::Reporter;
pub use scrobble_store::{
    AccountMismatch, AppendResult, FetchRunFinish, FetchRunStart, FetchStatus, ScrobbleStore,
    StorageKind,
};
