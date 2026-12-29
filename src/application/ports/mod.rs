//! Boundary traits implemented by infrastructure adapters.

pub mod clock;
pub mod music_source;
pub mod scrobble_store;

pub use clock::Clock;
pub use music_source::MusicSource;
pub use scrobble_store::ScrobbleStore;
