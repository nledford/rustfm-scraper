use anyhow::Result;
use num_format::ToFormattedString;

use crate::app::Fetch;
use crate::config::{Config, StorageFormat};
use crate::data::db;
use crate::domain::{History, Scrobble, window};
use crate::{data, lastfm, utils};

pub async fn fetch(f: Fetch, config: Config) -> Result<()> {
    let username = f.username.unwrap_or(config.default_username.clone());

    println!("Fetching user profile `{}`...", username);
    let user = lastfm::profile::fetch_profile(&username, &config.api_key).await?;

    println!("Username: {}", user.name);
    println!(
        "Number of scrobbles: {}",
        user.play_count.to_formatted_string(&utils::get_locale())
    );

    let file_format = match config.storage_format {
        StorageFormat::Csv => "csv",
        StorageFormat::Json => "json",
        StorageFormat::Sqlite => "db",
    };

    // Timestamp from sqlite database, if used
    let mut most_recent_timestamp: i64 = 0;

    // Data from CSV/JSON files
    let mut saved_tracks = History::default();

    if !f.new_file {
        if file_format == "db" {
            let pool = db::get_sqlite_pool(&config.default_username).await?;
            most_recent_timestamp = match db::get_most_recent_scrobble(&pool).await {
                Ok(timestamp) => timestamp,
                Err(_) => {
                    println!("Existing Sqlite database not found. Creating one now...");
                    db::build_sqlite_database(&config.default_username).await?;
                    0
                }
            }
        } else {
            saved_tracks = match data::load_from_file(&user.name, file_format) {
                Ok(saved_scrobbles) => saved_scrobbles,
                Err(_) => {
                    println!(
                        "Existing file for `{}` not found. Creating new file...",
                        user.name
                    );
                    History::default()
                }
            }
        }
    }

    let page = match f.page {
        Some(page) if page > 0 => page,
        _ => 1,
    };

    let limit = match f.limit {
        Some(limit) if limit > 0 => limit.min(1000),
        _ => 1000,
    };

    let from = f.from.unwrap_or(0);

    let to = f.to.unwrap_or_else(utils::get_current_unix_timestamp);

    let min_timestamp = window::min_timestamp(
        f.current_day,
        utils::get_current_day_start_unix_timestamp(),
        from,
        saved_tracks.most_recent().map(|track| track.timestamp_utc),
        most_recent_timestamp,
    );

    let new_tracks = lastfm::recently_played::fetch_tracks(
        &user,
        &config.api_key,
        page,
        limit,
        min_timestamp,
        to,
    )
    .await?;

    if new_tracks.is_empty() {
        println!("No new tracks were retrieved from Last.fm");
        return Ok(());
    }

    let new_scrobbles = new_tracks
        .iter()
        .map(data::scrobble_from_track)
        .collect::<Result<Vec<Scrobble>>>()?;
    let new_tracks_len = new_scrobbles.len();
    let new_history = History::new(new_scrobbles);

    let new_total = if file_format != "db" {
        if !saved_tracks.is_empty() {
            match new_tracks_len {
                1 => println!("Saving one new track to existing file..."),
                _ => println!(
                    "Saving {} new tracks to existing file...",
                    new_tracks_len.to_formatted_string(&utils::get_locale())
                ),
            }
            data::append_to_file(
                new_history.as_slice(),
                &mut saved_tracks,
                &user.name,
                file_format,
            )?
        } else {
            println!(
                "Saving {} tracks to file...",
                new_tracks_len.to_formatted_string(&utils::get_locale())
            );
            data::save_to_file(new_history.as_slice(), &user.name, file_format)?
        }
    } else {
        if most_recent_timestamp != 0 {
            match new_tracks_len {
                1 => println!("Saving one new track to existing file..."),
                _ => println!(
                    "Saving {} new tracks to existing file...",
                    new_tracks_len.to_formatted_string(&utils::get_locale())
                ),
            }
        } else {
            println!(
                "Saving {} tracks to file...",
                new_tracks_len.to_formatted_string(&utils::get_locale())
            );
        }
        let pool = db::get_sqlite_pool(&config.default_username).await?;
        db::insert_scrobbles(&new_history, &pool).await?
    };

    if new_total != user.play_count && !f.current_day {
        println!(
            "{} scrobbles were saved to the file, when {} scrobbles were expected.",
            new_total.to_formatted_string(&utils::get_locale()),
            user.play_count.to_formatted_string(&utils::get_locale())
        );
        println!("Please consider creating a new file with the new file flag. `-n`");
    } else {
        match new_total {
            1 => println!("One scrobble saved"),
            _ => println!(
                "{} scrobbles saved.",
                new_total.to_formatted_string(&utils::get_locale())
            ),
        }
    }

    Ok(())
}
