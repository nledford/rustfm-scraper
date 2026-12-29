//! Binary-private command handlers.
//!
//! These functions compose library ports with concrete infrastructure adapters.
//! Keeping them outside `main.rs` leaves the entry point focused on process
//! bootstrap and command dispatch.

use std::env;
use std::io;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

use rustfm_scraper::application::config::Config;
use rustfm_scraper::application::export::{ExportHistory, ExportRequest};
use rustfm_scraper::application::ports::{CredentialStore, ScrobbleStore};
use rustfm_scraper::cli::export::{KoitoExport, TealExport};
use rustfm_scraper::cli::presentation::ConsoleReporter;
use rustfm_scraper::infrastructure::clock::SystemClock;
use rustfm_scraper::infrastructure::credentials::EnvCredentialStore;
use rustfm_scraper::infrastructure::destinations::{
    KeyringAuthStore, KoitoApiDestination, KoitoFileDestination, TealDestination,
    TealOAuthDestination, login_or_resume, logout,
};
use rustfm_scraper::infrastructure::lastfm::LastFmClient;
use rustfm_scraper::infrastructure::storage::{SqliteStore, Storage};

/// Export SQLite history to a Koito file or API destination.
pub(crate) async fn export_koito(
    store: &SqliteStore,
    clock: &SystemClock,
    reporter: &mut ConsoleReporter<io::Stdout>,
    request: ExportRequest,
    koito: KoitoExport,
) -> Result<()> {
    if let Some(api_url) = koito.api_url {
        let api_key = EnvCredentialStore::new()
            .get("RUSTFM_KOITO_API_KEY")?
            .unwrap_or_default();
        let destination = KoitoApiDestination::new(&api_url, api_key)?;
        ExportHistory::new(store, store, &destination, clock)
            .execute(request, reporter)
            .await?;
    } else {
        let output_dir = match koito.output_dir {
            Some(dir) => dir,
            None => data_dir()?.join("exports").join("koito"),
        };
        let destination = KoitoFileDestination::new(output_dir);
        ExportHistory::new(store, store, &destination, clock)
            .execute(request, reporter)
            .await?;
    }
    Ok(())
}

/// Export SQLite history to teal.fm, using OAuth/keyring by default or an
/// explicit environment token for automation.
pub(crate) async fn export_teal(
    store: &SqliteStore,
    clock: &SystemClock,
    reporter: &mut ConsoleReporter<io::Stdout>,
    request: ExportRequest,
    teal: TealExport,
    yes: bool,
) -> Result<()> {
    if teal.logout {
        let removed = logout(KeyringAuthStore::keyring()).await?;
        if removed {
            println!("Logged out of teal.fm OAuth session.");
        } else {
            println!("No stored teal.fm OAuth session found.");
        }
        return Ok(());
    }
    let did = teal
        .did
        .or_else(|| env::var("RUSTFM_TEAL_DID").ok())
        .filter(|value| !value.trim().is_empty())
        .context("teal.fm DID is required; set --did or RUSTFM_TEAL_DID")?;
    let pds_url = teal
        .pds_url
        .or_else(|| env::var("RUSTFM_TEAL_PDS").ok())
        .filter(|value| !value.trim().is_empty())
        .unwrap_or_else(|| "https://bsky.social".to_string());
    let access_token = EnvCredentialStore::new()
        .get("RUSTFM_TEAL_ACCESS_TOKEN")?
        .unwrap_or_default();
    if !request.dry_run && !yes {
        anyhow::bail!(
            "teal.fm records are public; pass --yes to confirm publishing to {}",
            did
        );
    }
    if !request.dry_run && access_token.trim().is_empty() {
        let (agent, oauth_did, oauth_pds) =
            login_or_resume(Some(&did), KeyringAuthStore::keyring()).await?;
        let destination = TealOAuthDestination::new(agent, oauth_did, &oauth_pds)?;
        ExportHistory::new(store, store, &destination, clock)
            .execute(request, reporter)
            .await?;
        return Ok(());
    }
    let destination = TealDestination::new(&pds_url, did, access_token)?;
    ExportHistory::new(store, store, &destination, clock)
        .execute(request, reporter)
        .await?;
    Ok(())
}

/// Resolve the application data directory, honoring `RUSTFM_DATA_DIR`.
pub(crate) fn data_dir() -> Result<PathBuf> {
    if let Ok(path) = env::var("RUSTFM_DATA_DIR")
        && !path.trim().is_empty()
    {
        return Ok(PathBuf::from(path));
    }
    let base = dirs::data_dir().context("Could not determine data directory")?;
    Ok(base.join(env!("CARGO_CRATE_NAME")))
}

/// Build a Last.fm client, allowing `RUSTFM_API_URL` to override the endpoint.
pub(crate) fn lastfm_client(api_key: &str) -> Result<LastFmClient> {
    match env::var("RUSTFM_API_URL") {
        Ok(url) if !url.is_empty() => LastFmClient::with_base_url(api_key, url),
        _ => LastFmClient::new(api_key),
    }
}

/// Initialize the selected storage backend and close its pool cleanly.
pub(crate) async fn ensure_storage_ready(config: &Config, data_dir: &Path) -> Result<()> {
    let storage = Storage::new(config.storage_format.clone(), data_dir);
    let result = storage.ensure_ready().await;
    storage.close().await?;
    result
}
