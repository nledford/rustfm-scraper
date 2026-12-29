use std::env;
use std::io::{self, Write};
use std::path::Path;

use anyhow::Result;
use clap::Parser;

use rustfm_scraper::application::config::Config;
use rustfm_scraper::application::ports::{ConfigStore, ScrobbleStore};
use rustfm_scraper::application::{CalculateStats, FetchHistory};
use rustfm_scraper::cli::config::ConfigSubCommand;
use rustfm_scraper::cli::presentation::ConsoleReporter;
use rustfm_scraper::cli::{Opts, SubCommand};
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
    let data_dir = env::current_dir()?;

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

            FetchHistory::new(&music_source, &storage, &clock)
                .execute(request, &mut reporter)
                .await?;
        }
        SubCommand::Stats(s) => {
            let username = s.username.unwrap_or(config.default_username.clone());
            let storage = Storage::new(config.storage_format, &data_dir);
            let mut reporter = ConsoleReporter::new(io::stdout());

            CalculateStats::new(&storage)
                .execute(&username, &mut reporter)
                .await?;
        }
    }

    println!("\nDone!");

    Ok(())
}

fn lastfm_client(api_key: &str) -> Result<LastFmClient> {
    match env::var("RUSTFM_API_URL") {
        Ok(url) if !url.is_empty() => LastFmClient::with_base_url(api_key, url),
        _ => LastFmClient::new(api_key),
    }
}

async fn ensure_storage_ready(config: &Config, data_dir: &Path) -> Result<()> {
    Storage::new(config.storage_format.clone(), data_dir)
        .ensure_ready(&config.default_username)
        .await
}
