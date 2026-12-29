use std::env;
use std::path::PathBuf;

use anyhow::{Context, Result};

use crate::domain::{History, Scrobble};

mod csv;
pub mod db;
mod json;
pub mod record;

pub use record::scrobble_from_track;

const VALID_EXTENSIONS: [&str; 2] = ["csv", "json"];

fn validate_extension(extension: &str) -> Result<()> {
    if !VALID_EXTENSIONS.contains(&extension) {
        anyhow::bail!("A valid extension was not provided.");
    }
    Ok(())
}

fn build_file_path(username: &str, extension: &str) -> Result<PathBuf> {
    validate_extension(extension)?;

    let current_dir =
        env::current_dir().context("Error fetching current directory from environment")?;
    Ok(current_dir.join(format!("{}.{}", username, extension)))
}

pub fn check_if_file_exists(username: &str, extension: &str) -> Result<bool> {
    validate_extension(extension)?;

    let file = build_file_path(username, extension)?;

    Ok(file.exists())
}

pub fn find_which_file_exists(username: &str) -> Result<Option<&'static str>> {
    let exists = if check_if_file_exists(username, "csv")? {
        Some("csv")
    } else if check_if_file_exists(username, "json")? {
        Some("json")
    } else {
        None
    };

    Ok(exists)
}

pub fn save_to_file(scrobbles: &[Scrobble], username: &str, file_format: &str) -> Result<i32> {
    if file_format == "csv" {
        csv::save_to_csv(scrobbles, username)
    } else {
        json::save_to_json(scrobbles, username)
    }
}

pub fn append_to_file(
    scrobbles: &[Scrobble],
    saved_scrobbles: &mut History,
    username: &str,
    file_format: &str,
) -> Result<i32> {
    if file_format == "csv" {
        csv::append_to_csv(scrobbles, saved_scrobbles, username)
    } else {
        json::append_to_json(scrobbles, saved_scrobbles, username)
    }
}

pub fn load_from_any_file(username: &str) -> Result<History> {
    let file_format = find_which_file_exists(username)?.context("No valid file was found")?;
    load_from_file(username, file_format)
}

pub fn load_from_file(username: &str, file_format: &str) -> Result<History> {
    println!(
        "Loading saved scrobbles from `{}.{}`...",
        username, file_format
    );

    if file_format == "csv" {
        csv::load_from_csv(username)
    } else {
        json::load_from_json(username)
    }
}
