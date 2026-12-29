use anyhow::Result;
use num_format::ToFormattedString;

use crate::config::Config;
use crate::{app, data, utils};

pub fn stats(s: app::Stats, config: Config) -> Result<()> {
    let username = s.username.unwrap_or(config.default_username);

    if data::find_which_file_exists(&username)?.is_none() {
        println!(
            "No file for `{}` exists. Stats cannot be calculated.",
            username
        );
        return Ok(());
    }

    let saved_scrobbles = data::load_from_any_file(&username)?;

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
