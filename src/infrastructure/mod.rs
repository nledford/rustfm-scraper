//! Infrastructure adapters that implement application ports.

pub mod calendar;
pub mod clock;
pub mod config;
pub mod credentials;
pub mod destinations;
pub(crate) mod fs;
pub mod lastfm;
pub mod storage;
pub mod update;
