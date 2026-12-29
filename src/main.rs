use std::env;
use std::io::{self, Write};

use anyhow::Result;
use clap::Parser;

use rustfm_scraper::application::ports::ConfigStore;
use rustfm_scraper::cli;
use rustfm_scraper::cli::config::ConfigSubCommand;
use rustfm_scraper::cli::{Opts, SubCommand};
use rustfm_scraper::config::FileConfigStore;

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
    let store = FileConfigStore::default_path()?;
    let data_dir = env::current_dir()?;

    let config = {
        let mut input = io::stdin().lock();
        let mut output = io::stdout().lock();
        let config =
            cli::config::load_or_initialize_config(&store, &mut input, &mut output, &data_dir)
                .await?;
        output.flush()?;
        config
    };

    match opts.subcmd {
        SubCommand::Config(c) => match c.subcmd {
            ConfigSubCommand::Delete(_) => store.delete()?,
            ConfigSubCommand::Print(p) => {
                let mut output = io::stdout().lock();
                cli::config::print_config(&config, p.full_config, &mut output)?;
                output.flush()?;
            }
            ConfigSubCommand::Update(_) => {
                let config = {
                    let mut input = io::stdin().lock();
                    let mut output = io::stdout().lock();
                    let config =
                        cli::config::update_config(&store, config, &mut input, &mut output)?;
                    output.flush()?;
                    config
                };
                cli::config::ensure_sqlite_database(&config, &data_dir).await?;
            }
        },
        SubCommand::Fetch(f) => cli::fetch::run(f, config, &data_dir).await?,
        SubCommand::Stats(s) => cli::stats::run(s, config, &data_dir).await?,
    }

    println!("\nDone!");

    Ok(())
}
