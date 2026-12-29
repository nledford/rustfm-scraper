//! Last.fm HTTP adapter: wire DTOs, HTTP client, and DTO-to-domain mapping.

mod client;
pub mod dto;
pub mod mapping;

pub use client::LastFmClient;
pub use mapping::scrobble_from_track;
