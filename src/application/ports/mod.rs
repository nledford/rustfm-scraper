//! Boundary traits implemented by infrastructure adapters.

pub mod clock;
pub mod config_store;
pub mod music_source;
pub mod reporter;
pub mod scrobble_store;

pub use clock::Clock;
pub use config_store::{ConfigLoadResult, ConfigStore};
pub use music_source::MusicSource;
pub use reporter::Reporter;
pub use scrobble_store::{ScrobbleStore, StorageKind};
