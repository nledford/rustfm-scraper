use clap::{Parser, Subcommand};

use crate::cli::config::ConfigSubCommand;

pub mod config;
pub mod fetch;
pub mod presentation;
pub mod stats;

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
    Fetch(Fetch),
    Stats(Stats),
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
    /// A Last.fm username
    #[arg(short)]
    pub username: Option<String>,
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
    /// Create new file, rather than append tracks to an existing file
    #[arg(short = 'n')]
    pub new_file: bool,
    /// Fetches all new tracks from beginning of current day, rather than since last saved track
    #[arg(long)]
    pub current_day: bool,
}

/// A subcommand for calculating stats from a saved file
#[derive(clap::Args)]
pub struct Stats {
    /// A Last.fm username
    #[arg(short)]
    pub username: Option<String>,
}
