//! Pure domain rules for scrobbles, history, statistics, and users.
//!
//! This module performs no I/O and does not depend on HTTP, SQL, file formats,
//! command-line parsing, or the ambient clock.

pub mod history;
pub mod scrobble;
pub mod stats;
pub mod time;
pub mod user;
pub mod window;

pub use history::History;
pub use scrobble::Scrobble;
pub use stats::Stats;
pub use user::UserProfile;
