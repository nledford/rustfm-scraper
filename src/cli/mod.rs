use clap::{Parser, Subcommand};

use crate::cli::config::ConfigSubCommand;
use crate::cli::export::Export;

pub mod config;
pub mod export;
pub mod fetch;
pub mod presentation;

/// Provides commands to download your listening history from Last.fm and export it to several formats
#[derive(Parser)]
#[command(version, about, author)]
pub struct Opts {
    #[command(subcommand)]
    pub subcmd: SubCommand,
}

/// Application subcommands, which include configuring the application, fetching data from Last.fm, and crunching statistics
#[derive(Subcommand)]
pub enum SubCommand {
    Config(Config),
    Export(Export),
    Fetch(Fetch),
    Stats(Stats),
    /// Check for or install a newer release from GitHub Releases
    Update(UpdateOptions),
}

/// Provides commands for interacting with the application's configuration file
#[derive(clap::Args)]
pub struct Config {
    #[command(subcommand)]
    pub subcmd: ConfigSubCommand,
}

/// A subcommand for fetching your listening history from Last.fm
#[derive(clap::Args)]
pub struct Fetch {
    /// The page number to fetch. Defaults to first page.
    #[arg(short)]
    pub page: Option<i32>,
    /// The number of results to fetch per page. Defaults to 50. Maximum is 200.
    #[arg(short)]
    pub limit: Option<i32>,
    /// Beginning timestamp of a range - only display scrobbles after this time, in UNIX timestamp format
    #[arg(short)]
    pub from: Option<i64>,
    /// End timestamp of a range - only display scrobbles before this time, in UNIX timestamp format
    #[arg(short)]
    pub to: Option<i64>,
    /// Replace the saved history, rather than append tracks to it
    #[arg(short = 'n')]
    pub new_file: bool,
    /// Fetches all new tracks from beginning of current day, rather than since last saved track
    #[arg(long)]
    pub current_day: bool,
}

/// A subcommand for calculating stats from the saved history
#[derive(clap::Args)]
pub struct Stats {}

/// Options for the self-update command.
#[derive(clap::Args)]
pub struct UpdateOptions {
    /// Only report whether a newer release is available
    #[arg(long)]
    pub check: bool,
    /// Install without the interactive confirmation prompt
    #[arg(long, short)]
    pub yes: bool,
}
