use std::io;
use std::path::Path;

use anyhow::Result;

use crate::application::{FetchHistory, FetchRequest};
use crate::cli::Fetch;
use crate::cli::presentation::ConsoleReporter;
use crate::config::Config;
use crate::infrastructure::clock::SystemClock;
use crate::infrastructure::lastfm::LastFmClient;
use crate::infrastructure::storage::Storage;

pub async fn run(f: Fetch, config: Config, data_dir: &Path) -> Result<()> {
    let username = f.username.unwrap_or(config.default_username.clone());
    let music_source = match std::env::var("RUSTFM_API_URL") {
        Ok(url) if !url.is_empty() => LastFmClient::with_base_url(&config.api_key, url)?,
        _ => LastFmClient::new(&config.api_key)?,
    };
    let store = Storage::new(config.storage_format.clone(), data_dir);
    let clock = SystemClock::new();
    let mut reporter = ConsoleReporter::new(io::stdout());

    let request = FetchRequest {
        username,
        page: f.page,
        limit: f.limit,
        from: f.from,
        to: f.to,
        new_file: f.new_file,
        current_day: f.current_day,
    };

    FetchHistory::new(&music_source, &store, &clock)
        .execute(request, &mut reporter)
        .await?;
    Ok(())
}
