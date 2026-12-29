use std::fs::File;
use std::io::{BufReader, BufWriter};
use std::path::{Path, PathBuf};
use std::{fs, io};

use anyhow::Result;
use serde::{Deserialize, Serialize};

use crate::data::db;

static CRATE_NAME: &str = env!("CARGO_CRATE_NAME");

#[derive(Deserialize, Serialize)]
pub enum StorageFormat {
    Csv,
    Json,
    Sqlite,
}

pub async fn initialize_config() -> Result<()> {
    println!("Config file does not exist. Creating one now...");

    let api_key = set_api_key();
    let username = set_username();
    let storage_format = set_storage_format()?;

    let config = Config::new(api_key, username, storage_format);

    config.save_config()?;

    if let StorageFormat::Sqlite = config.storage_format {
        db::build_sqlite_database(&config.default_username).await?;
    }

    Ok(())
}

/// Allows the user to change settings in the configuration file
pub async fn update_config() -> Result<()> {
    let config = Config::load_config().await?;

    let mut api_key = config.api_key;
    let mut username = config.default_username;
    let mut storage_format = config.storage_format;

    let mut choice = String::new();

    println!("Update API key? (y/n)");
    io::stdin()
        .read_line(&mut choice)
        .expect("Failed to read user selection");

    if choice.trim() == "y" {
        api_key = set_api_key();
    }

    choice.clear();
    println!("Update default username? (y/n)");
    io::stdin()
        .read_line(&mut choice)
        .expect("Failed to read user selection");

    if choice.trim() == "y" {
        username = set_username();
    }

    choice.clear();
    println!("Update storage format? (y/n)");
    io::stdin()
        .read_line(&mut choice)
        .expect("Failed to read user selection");

    if choice.trim() == "y" {
        storage_format = set_storage_format()?;
    }

    let config = Config::new(api_key, username, storage_format);
    config.save_config()?;

    if let StorageFormat::Sqlite = config.storage_format {
        db::build_sqlite_database(&config.default_username).await?;
    }

    Ok(())
}

fn read_line() -> String {
    let mut input = String::new();
    io::stdin()
        .read_line(&mut input)
        .expect("Failed to read input");
    input.trim().to_string()
}

fn set_api_key() -> String {
    println!("Enter your Last.fm API key: ");
    read_line()
}

fn set_username() -> String {
    println!("Enter your Last.fm username:");
    println!(
        "(You can retrieve the listening history for a different Last.fm user with the `-u` flag.)"
    );
    read_line()
}

fn set_storage_format() -> Result<StorageFormat> {
    let storage_format = loop {
        println!("Select how you would like to save your data: ");
        println!("1. CSV file");
        println!("2. JSON file");
        println!("3. Sqlite database");

        match read_line().as_str() {
            "1" => break StorageFormat::Csv,
            "2" => break StorageFormat::Json,
            "3" => break StorageFormat::Sqlite,
            _ => {
                println!("Invalid format selected. Valid values are 1, 2, or 3. Please try again.");
            }
        }
    };

    if let StorageFormat::Sqlite = storage_format {
        println!("Sqlite storage format was selected. Building database now...");
    }

    Ok(storage_format)
}

pub fn check_if_config_exists() -> bool {
    Path::exists(build_config_path().as_path())
}

#[derive(serde::Serialize, serde::Deserialize)]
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

    pub async fn load_config() -> Result<Self> {
        loop {
            let file = match File::open(build_config_path()) {
                Ok(file) => file,
                Err(err) if err.kind() == io::ErrorKind::NotFound => {
                    initialize_config().await?;
                    continue;
                }
                Err(err) => return Err(err.into()),
            };
            let reader = BufReader::new(file);

            match serde_json::from_reader(reader) {
                Ok(config) => return Ok(config),
                Err(_) => {
                    eprintln!("An error occurred with your config file. Please create a new one.");
                    initialize_config().await?;
                }
            }
        }
    }

    pub fn save_config(&self) -> Result<()> {
        let file = File::create(build_config_path())?;
        let writer = BufWriter::new(file);
        serde_json::to_writer(writer, &self)?;

        Ok(())
    }

    /// Deletes the configuration file
    pub fn delete_config(&self) -> Result<()> {
        let config_path = build_config_path();
        fs::remove_file(config_path)?;
        Ok(())
    }

    /// Prints the contents of the configuration file to the console.
    pub fn print_config(&self, full_config: bool) {
        let storage_format = match self.storage_format {
            StorageFormat::Csv => "CSV",
            StorageFormat::Json => "JSON",
            StorageFormat::Sqlite => "Sqlite",
        };

        println!("Current Configuration:");
        println!("Default Last.fm username: {}", self.default_username);
        println!("Default storage format: {}", storage_format);

        if full_config {
            println!("Current Last.fm API key: {}", self.api_key);
        }
    }
}

fn build_config_path() -> PathBuf {
    let config_dir = dirs::config_dir().expect("Could not determine config directory");

    let path = Path::new(config_dir.as_path());
    let path = path.join(CRATE_NAME);

    fs::create_dir_all(&path).expect("Path could not be created");

    path.join("config.json")
}
