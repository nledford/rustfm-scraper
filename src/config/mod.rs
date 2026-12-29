use std::path::PathBuf;

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};

pub mod store;

pub use store::FileConfigStore;

static CRATE_NAME: &str = env!("CARGO_CRATE_NAME");

#[derive(Debug, Clone, PartialEq, Eq, Deserialize, Serialize)]
pub enum StorageFormat {
    Csv,
    Json,
    Sqlite,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Config {
    pub api_key: String,
    pub default_username: String,
    pub storage_format: StorageFormat,
}

impl Config {
    pub fn new(api_key: String, default_username: String, storage_format: StorageFormat) -> Self {
        Self {
            api_key,
            default_username,
            storage_format,
        }
    }
}

/// Returns the platform configuration file path: `<config_dir>/rustfm_scraper/config.json`.
pub fn default_config_path() -> Result<PathBuf> {
    let config_dir = dirs::config_dir().context("Could not determine config directory")?;

    Ok(config_dir.join(CRATE_NAME).join("config.json"))
}
