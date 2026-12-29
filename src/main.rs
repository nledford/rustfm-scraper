use std::env;
use std::io::{self, Write};
use std::path::PathBuf;

use anyhow::{Context, Result};
use clap::Parser;

use rustfm_scraper::application::ports::{ConfigStore, ScrobbleStore};
use rustfm_scraper::application::{CalculateStats, FetchHistory};
use rustfm_scraper::cli::config::ConfigSubCommand;
use rustfm_scraper::cli::presentation::ConsoleReporter;
use rustfm_scraper::cli::{Opts, SubCommand};
use rustfm_scraper::infrastructure::calendar::SystemCalendar;
use rustfm_scraper::infrastructure::clock::SystemClock;
use rustfm_scraper::infrastructure::config::FileConfigStore;
use rustfm_scraper::infrastructure::lastfm::LastFmClient;
use rustfm_scraper::infrastructure::storage::Storage;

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
