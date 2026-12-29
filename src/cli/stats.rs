use std::io;
use std::path::Path;

use anyhow::Result;

use crate::application::CalculateStats;
use crate::cli::Stats;
use crate::cli::presentation::ConsoleReporter;
use crate::config::Config;
use crate::infrastructure::storage::Storage;

pub async fn run(s: Stats, config: Config, data_dir: &Path) -> Result<()> {
    let username = s.username.unwrap_or(config.default_username);
    let store = Storage::new(config.storage_format, data_dir);
    let mut reporter = ConsoleReporter::new(io::stdout());

    CalculateStats::new(&store)
        .execute(&username, &mut reporter)
        .await?;
    Ok(())
}
