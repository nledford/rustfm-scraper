use std::io::{BufRead, Write};
use std::path::Path;

use anyhow::{Context, Result, bail};

use crate::application::ports::{ConfigLoadResult, ConfigStore, ScrobbleStore};
use crate::config::{Config, StorageFormat};
use crate::infrastructure::storage::SqliteStore;

/// Loads the stored configuration, creating one through interactive prompts when
/// it is missing or unreadable.
pub async fn load_or_initialize_config(
    store: &dyn ConfigStore,
    input: &mut impl BufRead,
    output: &mut impl Write,
    data_dir: &Path,
) -> Result<Config> {
    loop {
        match store.load()? {
            ConfigLoadResult::Found(config) => return Ok(config),
            ConfigLoadResult::Missing => {
                let config = initialize_config(store, input, output)?;
                ensure_sqlite_database(&config, data_dir).await?;
            }
            ConfigLoadResult::Invalid => {
                eprintln!("An error occurred with your config file. Please create a new one.");
                let config = initialize_config(store, input, output)?;
                ensure_sqlite_database(&config, data_dir).await?;
            }
        }
    }
}

/// Prompts for a new configuration and saves it.
pub fn initialize_config(
    store: &dyn ConfigStore,
    input: &mut impl BufRead,
    output: &mut impl Write,
) -> Result<Config> {
    writeln!(output, "Config file does not exist. Creating one now...")?;

    let api_key = prompt_api_key(input, output)?;
    let username = prompt_username(input, output)?;
    let storage_format = prompt_storage_format(input, output)?;

    let config = Config::new(api_key, username, storage_format);
    store.save(&config)?;

    Ok(config)
}

/// Prompts for changes to the existing configuration and saves the result.
pub fn update_config(
    store: &dyn ConfigStore,
    config: Config,
    input: &mut impl BufRead,
    output: &mut impl Write,
) -> Result<Config> {
    let mut api_key = config.api_key;
    let mut username = config.default_username;
    let mut storage_format = config.storage_format;

    writeln!(output, "Update API key? (y/n)")?;
    if prompt_yes_no(input)? {
        api_key = prompt_api_key(input, output)?;
    }

    writeln!(output, "Update default username? (y/n)")?;
    if prompt_yes_no(input)? {
        username = prompt_username(input, output)?;
    }

    writeln!(output, "Update storage format? (y/n)")?;
    if prompt_yes_no(input)? {
        storage_format = prompt_storage_format(input, output)?;
    }

    let config = Config::new(api_key, username, storage_format);
    store.save(&config)?;

    Ok(config)
}

/// Writes the configuration summary, hiding the API key unless `full_config` is set.
pub fn print_config(config: &Config, full_config: bool, output: &mut impl Write) -> Result<()> {
    let storage_format = match config.storage_format {
        StorageFormat::Csv => "CSV",
        StorageFormat::Json => "JSON",
        StorageFormat::Sqlite => "Sqlite",
    };

    writeln!(output, "Current Configuration:")?;
    writeln!(
        output,
        "Default Last.fm username: {}",
        config.default_username
    )?;
    writeln!(output, "Default storage format: {}", storage_format)?;

    if full_config {
        writeln!(output, "Current Last.fm API key: {}", config.api_key)?;
    }
    Ok(())
}

/// Builds the SQLite database when the configuration selects SQLite storage.
pub async fn ensure_sqlite_database(config: &Config, data_dir: &Path) -> Result<()> {
    if let StorageFormat::Sqlite = config.storage_format {
        SqliteStore::new(data_dir)
            .ensure_ready(&config.default_username)
            .await?;
    }

    Ok(())
}

fn read_line(reader: &mut impl BufRead) -> Result<String> {
    let mut input = String::new();
    let read = reader
        .read_line(&mut input)
        .context("Failed to read input")?;
    if read == 0 {
        bail!("Input ended before a selection was provided.");
    }
    Ok(input.trim().to_string())
}

fn prompt_yes_no(reader: &mut impl BufRead) -> Result<bool> {
    Ok(read_line(reader)? == "y")
}

fn prompt_api_key(reader: &mut impl BufRead, writer: &mut impl Write) -> Result<String> {
    writeln!(writer, "Enter your Last.fm API key: ")?;
    read_line(reader)
}

fn prompt_username(reader: &mut impl BufRead, writer: &mut impl Write) -> Result<String> {
    writeln!(writer, "Enter your Last.fm username:")?;
    writeln!(
        writer,
        "(You can retrieve the listening history for a different Last.fm user with the `-u` flag.)"
    )?;
    read_line(reader)
}

fn prompt_storage_format(
    reader: &mut impl BufRead,
    writer: &mut impl Write,
) -> Result<StorageFormat> {
    let storage_format = loop {
        writeln!(writer, "Select how you would like to save your data: ")?;
        writeln!(writer, "1. CSV file")?;
        writeln!(writer, "2. JSON file")?;
        writeln!(writer, "3. Sqlite database")?;

        match read_line(reader)?.as_str() {
            "1" => break StorageFormat::Csv,
            "2" => break StorageFormat::Json,
            "3" => break StorageFormat::Sqlite,
            _ => {
                writeln!(
                    writer,
                    "Invalid format selected. Valid values are 1, 2, or 3. Please try again."
                )?;
            }
        }
    };

    if let StorageFormat::Sqlite = storage_format {
        writeln!(
            writer,
            "Sqlite storage format was selected. Building database now..."
        )?;
    }

    Ok(storage_format)
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::io::Cursor;
    use std::path::PathBuf;
    use std::sync::atomic::{AtomicU64, Ordering};

    use super::*;
    use crate::config::FileConfigStore;

    static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);

    struct TempDir {
        path: PathBuf,
    }

    impl TempDir {
        fn new() -> Self {
            let id = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "rustfm-scraper-config-workflow-{}-{id}",
                std::process::id()
            ));
            fs::create_dir_all(&path).unwrap();
            Self { path }
        }

        fn join(&self, name: &str) -> PathBuf {
            self.path.join(name)
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    fn saved(store: &FileConfigStore) -> Config {
        match store.load().unwrap() {
            ConfigLoadResult::Found(config) => config,
            _ => panic!("expected a saved configuration"),
        }
    }

    #[test]
    fn initialize_config_prompts_and_saves_without_touching_user_config() {
        let dir = TempDir::new();
        let store = FileConfigStore::new(dir.join("config.json"));
        let mut input = Cursor::new(b"secret-key\ntester\n2\n");
        let mut output = Vec::new();

        let config = initialize_config(&store, &mut input, &mut output).unwrap();

        assert_eq!(
            config,
            Config::new(
                "secret-key".to_string(),
                "tester".to_string(),
                StorageFormat::Json
            )
        );
        assert_eq!(saved(&store), config);
        let prompt = String::from_utf8(output).unwrap();
        assert!(prompt.contains("Config file does not exist. Creating one now..."));
        assert!(prompt.contains("Select how you would like to save your data:"));
    }

    #[test]
    fn initialize_config_reprompts_after_invalid_storage_format() {
        let dir = TempDir::new();
        let store = FileConfigStore::new(dir.join("config.json"));
        let mut input = Cursor::new(b"key\nuser\n9\n1\n");
        let mut output = Vec::new();

        let config = initialize_config(&store, &mut input, &mut output).unwrap();

        assert_eq!(config.storage_format, StorageFormat::Csv);
        let prompt = String::from_utf8(output).unwrap();
        assert!(
            prompt.contains(
                "Invalid format selected. Valid values are 1, 2, or 3. Please try again."
            )
        );
    }

    #[test]
    fn update_config_keeps_unchanged_values() {
        let dir = TempDir::new();
        let store = FileConfigStore::new(dir.join("config.json"));
        let original = Config::new(
            "old-key".to_string(),
            "old-user".to_string(),
            StorageFormat::Csv,
        );
        store.save(&original).unwrap();
        let mut input = Cursor::new(b"n\nn\nn\n");
        let mut output = Vec::new();

        let updated = update_config(&store, original.clone(), &mut input, &mut output).unwrap();

        assert_eq!(updated, original);
        assert_eq!(saved(&store), original);
    }

    #[test]
    fn update_config_saves_changed_values() {
        let dir = TempDir::new();
        let store = FileConfigStore::new(dir.join("config.json"));
        let original = Config::new(
            "old-key".to_string(),
            "old-user".to_string(),
            StorageFormat::Csv,
        );
        store.save(&original).unwrap();
        let mut input = Cursor::new(b"y\nnew-key\ny\nnew-user\ny\n3\n");
        let mut output = Vec::new();

        let updated = update_config(&store, original, &mut input, &mut output).unwrap();

        let expected = Config::new(
            "new-key".to_string(),
            "new-user".to_string(),
            StorageFormat::Sqlite,
        );
        assert_eq!(updated, expected);
        assert_eq!(saved(&store), expected);
        let prompt = String::from_utf8(output).unwrap();
        assert!(prompt.contains("Sqlite storage format was selected. Building database now..."));
    }

    #[tokio::test]
    async fn load_or_initialize_uses_existing_config_without_prompting() {
        let dir = TempDir::new();
        let store = FileConfigStore::new(dir.join("config.json"));
        let existing = Config::new("key".to_string(), "tester".to_string(), StorageFormat::Json);
        store.save(&existing).unwrap();
        let mut input = Cursor::new(Vec::new());
        let mut output = Vec::new();

        let loaded = load_or_initialize_config(&store, &mut input, &mut output, &dir.path)
            .await
            .unwrap();

        assert_eq!(loaded, existing);
        assert!(output.is_empty());
    }

    #[tokio::test]
    async fn load_or_initialize_creates_missing_config() {
        let dir = TempDir::new();
        let store = FileConfigStore::new(dir.join("config.json"));
        let mut input = Cursor::new(b"key\ntester\n1\n");
        let mut output = Vec::new();

        let loaded = load_or_initialize_config(&store, &mut input, &mut output, &dir.path)
            .await
            .unwrap();

        let expected = Config::new("key".to_string(), "tester".to_string(), StorageFormat::Csv);
        assert_eq!(loaded, expected);
        assert_eq!(saved(&store), expected);
    }
}
