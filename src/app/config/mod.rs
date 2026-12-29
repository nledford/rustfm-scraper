use clap::{Args, Subcommand};

pub mod workflow;

pub use workflow::{
    ensure_sqlite_database, initialize_config, load_or_initialize_config, print_config,
    update_config,
};

#[derive(Subcommand)]
pub enum ConfigSubCommand {
    Delete(Delete),
    Print(Print),
    Update(Update),
}

#[derive(Args)]
pub struct Delete {}

#[derive(Args)]
pub struct Print {
    /// Prints entire configuration file, including Last.fm API key
    #[arg(short = 'f')]
    pub full_config: bool,
}

#[derive(Args)]
pub struct Update {}
