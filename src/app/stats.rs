use std::path::Path;

use anyhow::Result;
use num_format::ToFormattedString;

use crate::application::ports::ScrobbleStore;
use crate::config::Config;
use crate::infrastructure::storage::Storage;
use crate::{app, utils};

pub async fn stats(s: app::Stats, config: Config, data_dir: &Path) -> Result<()> {
    let username = s.username.unwrap_or(config.default_username);

    let store = Storage::new(config.storage_format, data_dir);
    let Some(saved_scrobbles) = store.load(&username).await? else {
        println!(
            "No file for `{}` exists. Stats cannot be calculated.",
            username
        );
        return Ok(());
    };

    println!("Crunching stats for {}...\n", username);
    let stats = saved_scrobbles.generate_stats();

    println!("STATS:\n");
    println!("Average Tracks Per Day:   {}", stats.average_tracks_per_day);
    println!(
        "Average Tracks Per Week:  {}",
        stats.average_tracks_per_week
    );
    println!(
        "Average Tracks Per Month: {}",
        stats.average_tracks_per_month
    );
    println!(
        "Average Tracks Per Year:  {}",
        stats.average_tracks_per_year
    );
    println!(
        "Best Month: {} ({} scrobbles)",
        stats.best_month.0,
        stats.best_month.1.to_formatted_string(&utils::get_locale())
    );

    Ok(())
}
