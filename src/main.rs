//! Process entry point and composition root for the rustfm-scraper binary.
use std::env;
use std::io::{self, Write};

use anyhow::Result;
use clap::Parser;

mod commands;

// Command implementations and concrete adapter wiring live in `commands`.
use commands::{data_dir, ensure_storage_ready, export_koito, export_teal, lastfm_client};
use rustfm_scraper::application::export::ExportRequest;
use rustfm_scraper::application::ports::{ConfigStore, ScrobbleStore};
use rustfm_scraper::application::{CalculateStats, FetchHistory};
use rustfm_scraper::cli::config::ConfigSubCommand;
use rustfm_scraper::cli::export::ExportDestination;
use rustfm_scraper::cli::presentation::ConsoleReporter;
use rustfm_scraper::cli::{Opts, SubCommand};
use rustfm_scraper::infrastructure::calendar::SystemCalendar;
use rustfm_scraper::infrastructure::clock::SystemClock;
use rustfm_scraper::infrastructure::config::FileConfigStore;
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
            let mut reporter = ConsoleReporter::new(io::stdout()).with_storage_kind(storage.kind());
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
            let mut reporter = ConsoleReporter::new(io::stdout()).with_storage_kind(storage.kind());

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
