use std::path::Path;

use anyhow::Result;
use num_format::ToFormattedString;

use crate::app::Fetch;
use crate::application::ports::{MusicSource, ScrobbleStore};
use crate::config::{Config, StorageFormat};
use crate::domain::{History, window};
use crate::infrastructure::lastfm::LastFmClient;
use crate::infrastructure::storage::Storage;
use crate::utils;

pub async fn fetch(f: Fetch, config: Config, data_dir: &Path) -> Result<()> {
    let username = f.username.unwrap_or(config.default_username.clone());

    println!("Fetching user profile `{}`...", username);
    let music_source = LastFmClient::new(&config.api_key)?;
    let user = music_source.fetch_profile(&username).await?;

    println!("Username: {}", user.name);
    println!(
        "Number of scrobbles: {}",
        user.play_count.to_formatted_string(&utils::get_locale())
    );

    let store = Storage::new(config.storage_format.clone(), data_dir);
    let is_sqlite = matches!(config.storage_format, StorageFormat::Sqlite);

    // Timestamp from sqlite database, if used
    let mut most_recent_timestamp: i64 = 0;

    // Data from CSV/JSON files
    let mut saved_tracks = History::default();

    if !f.new_file {
        if is_sqlite {
            match store.most_recent(&config.default_username).await? {
                Some(timestamp) => most_recent_timestamp = timestamp + 10,
                None => {
                    println!("Existing Sqlite database not found. Creating one now...");
                    store.ensure_ready(&config.default_username).await?;
                }
            }
        } else {
            saved_tracks = match store.load(&user.name).await? {
                Some(saved_scrobbles) => saved_scrobbles,
                None => {
                    println!(
                        "Existing file for `{}` not found. Creating new file...",
                        user.name
                    );
                    History::default()
                }
            };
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

    println!("Fetching recent tracks...");
    let new_scrobbles = music_source
        .fetch_recent_tracks(&user, page, limit, min_timestamp, to)
        .await?;

    if new_scrobbles.is_empty() {
        println!("No new tracks were retrieved from Last.fm");
        return Ok(());
    }

    let new_tracks_len = new_scrobbles.len();
    let new_history = History::new(new_scrobbles);

    let new_total = if !is_sqlite {
        if !saved_tracks.is_empty() {
            match new_tracks_len {
                1 => println!("Saving one new track to existing file..."),
                _ => println!(
                    "Saving {} new tracks to existing file...",
                    new_tracks_len.to_formatted_string(&utils::get_locale())
                ),
            }
            store
                .append(&user.name, &mut saved_tracks, new_history.as_slice())
                .await?
        } else {
            println!(
                "Saving {} tracks to file...",
                new_tracks_len.to_formatted_string(&utils::get_locale())
            );
            store.save(&user.name, &new_history).await?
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
        store
            .append(
                &config.default_username,
                &mut saved_tracks,
                new_history.as_slice(),
            )
            .await?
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
