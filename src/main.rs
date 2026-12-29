use std::env;

use anyhow::Result;
use clap::Parser;

use rustfm_scraper::app::config::ConfigSubCommand;
use rustfm_scraper::app::{Opts, SubCommand};
use rustfm_scraper::config::Config;
use rustfm_scraper::{app, config};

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

    // First check if a config file has been created
    // If not, prompt the user to create one
    if !config::check_if_config_exists() {
        config::initialize_config().await?;
    }

    let config = Config::load_config().await?;

    match opts.subcmd {
        SubCommand::Config(c) => match c.subcmd {
            ConfigSubCommand::Delete(_) => config.delete_config()?,
            ConfigSubCommand::Print(p) => config.print_config(p.full_config),
            ConfigSubCommand::Update(_) => config::update_config().await?,
        },
        SubCommand::Fetch(f) => app::fetch::fetch(f, config).await?,
        SubCommand::Stats(s) => app::stats::stats(s, config)?,
    }

    println!("\nDone!");

    Ok(())
}
