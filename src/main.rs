use std::env;
use std::io::{self, Write};
use std::path::PathBuf;

use anyhow::{Context, Result};
use clap::Parser;

use rustfm_scraper::application::export::{ExportHistory, ExportRequest};
use rustfm_scraper::application::ports::{ConfigStore, CredentialStore, ScrobbleStore};
use rustfm_scraper::application::{CalculateStats, FetchHistory};
use rustfm_scraper::cli::config::ConfigSubCommand;
use rustfm_scraper::cli::export::{ExportDestination, KoitoExport, TealExport};
use rustfm_scraper::cli::presentation::ConsoleReporter;
use rustfm_scraper::cli::{Opts, SubCommand};
use rustfm_scraper::infrastructure::calendar::SystemCalendar;
use rustfm_scraper::infrastructure::clock::SystemClock;
use rustfm_scraper::infrastructure::config::FileConfigStore;
use rustfm_scraper::infrastructure::credentials::EnvCredentialStore;
use rustfm_scraper::infrastructure::destinations::{
    KeyringAuthStore, KoitoApiDestination, KoitoFileDestination, TealDestination,
    TealOAuthDestination, login_or_resume, logout,
};
use rustfm_scraper::infrastructure::lastfm::LastFmClient;
use rustfm_scraper::infrastructure::storage::{SqliteStore, Storage};

fn main() -> Result<()> {
    // Set this before the async runtime spawns any threads.
    unsafe { env::set_var("RUST_BACKTRACE", "1") };

    tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?
        .block_on(run())
}

async fn run() -> Result<()> {
    let opts = Opts::parse();
    if let SubCommand::Update(options) = opts.subcmd {
        println!(
            "{}",
            rustfm_scraper::infrastructure::update::run(options.check, options.yes)?
        );
        return Ok(());
    }
    let config_store = FileConfigStore::default_path()?;
    let data_dir = data_dir()?;

    let (config, created) = {
        let mut input = io::stdin().lock();
        let mut output = io::stdout().lock();
        let (config, created) = rustfm_scraper::cli::config::load_or_initialize_config(
            &config_store,
            &mut input,
            &mut output,
        )?;
        output.flush()?;
        (config, created)
    };
    if created {
        ensure_storage_ready(&config, &data_dir).await?;
    }

    match opts.subcmd {
        SubCommand::Config(c) => match c.subcmd {
            ConfigSubCommand::Delete(_) => config_store.delete()?,
            ConfigSubCommand::Print(p) => {
                let mut output = io::stdout().lock();
                rustfm_scraper::cli::config::print_config(&config, p.full_config, &mut output)?;
                output.flush()?;
            }
            ConfigSubCommand::Update(_) => {
                let config = {
                    let mut input = io::stdin().lock();
                    let mut output = io::stdout().lock();
                    let config = rustfm_scraper::cli::config::update_config(
                        &config_store,
                        config,
                        &mut input,
                        &mut output,
                    )?;
                    output.flush()?;
                    config
                };
                ensure_storage_ready(&config, &data_dir).await?;
            }
        },
        SubCommand::Export(e) => {
            if config.storage_format != rustfm_scraper::application::config::StorageFormat::Sqlite {
                anyhow::bail!(
                    "export requires SQLite storage; run `config update` and select SQLite first"
                );
            }
            let store = SqliteStore::new(&data_dir);
            let clock = SystemClock::new();
            let mut reporter = ConsoleReporter::new(io::stdout());
            let request = ExportRequest {
                from: e.from,
                to: e.to,
                dry_run: e.dry_run,
                fresh: e.fresh,
            };
            let result = match e.destination {
                ExportDestination::Koito(koito) => {
                    export_koito(&store, &clock, &mut reporter, request, koito).await
                }
                ExportDestination::Teal(teal) => {
                    export_teal(&store, &clock, &mut reporter, request, teal, e.yes).await
                }
            };
            store.close().await?;
            result?;
        }
        SubCommand::Fetch(f) => {
            let music_source = lastfm_client(&config.api_key)?;
            let storage = Storage::new(config.storage_format.clone(), &data_dir);
            let clock = SystemClock::new();
            let mut reporter = ConsoleReporter::new(io::stdout());
            let request = rustfm_scraper::cli::fetch::request(f, &config);

            let result = FetchHistory::new(&music_source, &storage, &clock)
                .execute(request, &mut reporter)
                .await;
            storage.close().await?;
            result?;
        }
        SubCommand::Update(_) => {
            unreachable!("update subcommand handled before config initialization")
        }
        SubCommand::Stats(_) => {
            let storage = Storage::new(config.storage_format, &data_dir);
            let calendar = SystemCalendar::from_env()?;
            let mut reporter = ConsoleReporter::new(io::stdout());

            let result = CalculateStats::new(&storage, &calendar)
                .execute(&config.default_username, &mut reporter)
                .await;
            storage.close().await?;
            result?;
        }
    }

    println!("\nDone!");
    println!(
        "Data provided by Last.fm — https://www.last.fm — subject to the Last.fm API Terms of Service (https://www.last.fm/api/tos)"
    );

    Ok(())
}

async fn export_koito(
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

async fn export_teal(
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

fn data_dir() -> Result<PathBuf> {
    if let Ok(path) = env::var("RUSTFM_DATA_DIR")
        && !path.trim().is_empty()
    {
        return Ok(PathBuf::from(path));
    }
    let base = dirs::data_dir().context("Could not determine data directory")?;
    Ok(base.join(env!("CARGO_CRATE_NAME")))
}

fn lastfm_client(api_key: &str) -> Result<LastFmClient> {
    match env::var("RUSTFM_API_URL") {
        Ok(url) if !url.is_empty() => LastFmClient::with_base_url(api_key, url),
        _ => LastFmClient::new(api_key),
    }
}

async fn ensure_storage_ready(
    config: &rustfm_scraper::application::config::Config,
    data_dir: &std::path::Path,
) -> Result<()> {
    let storage = Storage::new(config.storage_format.clone(), data_dir);
    let result = storage.ensure_ready().await;
    storage.close().await?;
    result
}
