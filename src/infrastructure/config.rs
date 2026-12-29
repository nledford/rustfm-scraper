use std::fs::{self, File};
use std::io::BufReader;
use std::path::{Path, PathBuf};

use anyhow::{Context, Result};

use crate::application::config::Config;
use crate::application::ports::{ConfigLoadResult, ConfigStore};
use crate::infrastructure::fs::{ensure_private_dir, set_private_file_permissions, write_atomic};

static CRATE_NAME: &str = env!("CARGO_CRATE_NAME");

/// Returns the platform configuration file path: `<config_dir>/rustfm_scraper/config.json`.
pub fn default_config_path() -> Result<PathBuf> {
    let config_dir = dirs::config_dir().context("Could not determine config directory")?;

    Ok(config_dir.join(CRATE_NAME).join("config.json"))
}

/// Persists configuration as JSON at a file path.
#[derive(Debug, Clone)]
pub struct FileConfigStore {
    path: PathBuf,
}

impl FileConfigStore {
    pub fn new(path: impl Into<PathBuf>) -> Self {
        Self { path: path.into() }
    }

    pub fn default_path() -> Result<Self> {
        Ok(Self::new(default_config_path()?))
    }

    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl ConfigStore for FileConfigStore {
    fn load(&self) -> Result<ConfigLoadResult> {
        if !self.path.exists() {
            return Ok(ConfigLoadResult::Missing);
        }

        if let Some(parent) = self.path.parent() {
            ensure_private_dir(parent)?;
        }
        set_private_file_permissions(&self.path)?;
        let file = File::open(&self.path).context("Error opening config file")?;
        let reader = BufReader::new(file);

        match serde_json::from_reader::<_, Config>(reader) {
            Ok(config) => Ok(ConfigLoadResult::Found(config)),
            Err(_) => Ok(ConfigLoadResult::Invalid),
        }
    }

    fn save(&self, config: &Config) -> Result<()> {
        write_atomic(&self.path, |file| {
            serde_json::to_writer_pretty(file, config).context("Error writing config file")?;
            Ok(())
        })
    }

    fn delete(&self) -> Result<()> {
        if self.path.exists() {
            fs::remove_file(&self.path).context("Error deleting config file")?;
        }

        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicU64, Ordering};

    use super::*;
    use crate::application::config::StorageFormat;

    static NEXT_TEMP: AtomicU64 = AtomicU64::new(0);

    struct TempDir {
        path: PathBuf,
    }

    impl TempDir {
        fn new() -> Self {
            let id = NEXT_TEMP.fetch_add(1, Ordering::Relaxed);
            let path = std::env::temp_dir().join(format!(
                "rustfm-scraper-config-store-{}-{id}",
                std::process::id()
            ));
            fs::create_dir_all(&path).unwrap();
            Self { path }
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.path);
        }
    }

    fn sample_config() -> Config {
        Config::new(
            "api-key".to_string(),
            "tester".to_string(),
            StorageFormat::Json,
        )
    }

    fn store_at(path: &Path) -> FileConfigStore {
        FileConfigStore::new(path)
    }

    #[test]
    fn load_reports_missing_config_without_creating_it() {
        let dir = TempDir::new();
        let path = dir.path.join("config.json");
        let store = store_at(&path);

        assert!(matches!(store.load().unwrap(), ConfigLoadResult::Missing));
        assert!(!path.exists());
    }

    #[test]
    fn save_and_load_round_trip_preserves_schema() {
        let dir = TempDir::new();
        let path = dir.path.join("nested/config.json");
        let store = store_at(&path);
        let config = sample_config();

        store.save(&config).unwrap();
        let loaded = store.load().unwrap();

        assert!(matches!(&loaded, ConfigLoadResult::Found(found) if found == &config));
        assert_eq!(store.path(), path);
    }

    #[test]
    fn load_reads_existing_json_format() {
        let dir = TempDir::new();
        let path = dir.path.join("config.json");
        fs::write(
            &path,
            r#"{
  "api_key": "api-key",
  "default_username": "tester",
  "storage_format": "Json"
}"#,
        )
        .unwrap();

        let store = store_at(&path);
        let loaded = store.load().unwrap();

        assert!(matches!(&loaded, ConfigLoadResult::Found(found) if found == &sample_config()));
    }

    #[test]
    fn load_reports_invalid_config() {
        let dir = TempDir::new();
        let path = dir.path.join("config.json");
        fs::write(&path, "{not json").unwrap();

        let store = store_at(&path);
        assert!(matches!(store.load().unwrap(), ConfigLoadResult::Invalid));
    }

    #[test]
    fn delete_removes_saved_config() {
        let dir = TempDir::new();
        let path = dir.path.join("config.json");
        let store = store_at(&path);
        store.save(&sample_config()).unwrap();

        store.delete().unwrap();

        assert!(!path.exists());
        assert!(matches!(store.load().unwrap(), ConfigLoadResult::Missing));
    }
}
