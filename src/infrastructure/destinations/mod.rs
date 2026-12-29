//! Outbound export destination adapters.

pub mod koito;
pub mod teal;

pub use koito::{KoitoApiDestination, KoitoFileDestination};
pub use teal::TealDestination;
