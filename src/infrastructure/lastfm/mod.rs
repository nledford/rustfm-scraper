//! Last.fm HTTP adapter: wire DTOs, HTTP client, and DTO-to-domain mapping.

mod client;
pub mod dto;
mod error;
pub mod mapping;

pub use client::{ClientTiming, LastFmClient};
pub use error::LastFmApiError;
pub use mapping::scrobble_from_track;
