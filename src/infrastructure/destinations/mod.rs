//! Outbound export destination adapters.

pub mod koito;
pub mod teal;
pub mod teal_oauth;

pub use koito::{KoitoApiDestination, KoitoFileDestination};
pub use teal::TealDestination;
pub use teal_oauth::{KeyringAuthStore, TealOAuthDestination, login_or_resume, logout};
