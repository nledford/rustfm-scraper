use anyhow::Result;

use crate::config::Config;
use crate::{app, data};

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
    stats.print();

    Ok(())
}
