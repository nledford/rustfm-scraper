//! Pure domain rules for scrobbles, history, statistics, and users.
//!
//! This module performs no I/O and does not depend on HTTP, SQL, file formats,
//! command-line parsing, or the ambient clock.

pub mod error;
pub mod history;
pub mod identity;
pub mod normalize;
pub mod scrobble;
pub mod stats;
pub mod time;
pub mod user;
pub mod window;

pub use error::DomainError;
pub use history::History;
pub use identity::{ScrobbleIdentity, TrackIdentity};
pub use normalize::{normalize_mbid, text_key};
pub use scrobble::{Scrobble, ScrobbleSeed};
pub use stats::Stats;
pub use user::UserProfile;
