use std::fs::{self, File};
use std::io::{self, BufReader, BufWriter};
use std::path::{Path, PathBuf};

use anyhow::Result;

use crate::application::ports::{ConfigLoadResult, ConfigStore};
use crate::config::{Config, default_config_path};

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
        let file = match File::open(&self.path) {
            Ok(file) => file,
            Err(err) if err.kind() == io::ErrorKind::NotFound => {
                return Ok(ConfigLoadResult::Missing);
            }
            Err(err) => return Err(err.into()),
        };

        match serde_json::from_reader(BufReader::new(file)) {
            Ok(config) => Ok(ConfigLoadResult::Found(config)),
            Err(_) => Ok(ConfigLoadResult::Invalid),
        }
    }

    fn save(&self, config: &Config) -> Result<()> {
        if let Some(parent) = self.path.parent()
            && !parent.as_os_str().is_empty()
        {
            fs::create_dir_all(parent)?;
        }

        let file = File::create(&self.path)?;
        let writer = BufWriter::new(file);
        serde_json::to_writer(writer, config)?;

        Ok(())
    }

    fn delete(&self) -> Result<()> {
        fs::remove_file(&self.path)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicU64, Ordering};

    use super::*;
    use crate::config::StorageFormat;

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

        fn join(&self, name: &str) -> PathBuf {
            self.path.join(name)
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
        let path = dir.join("config.json");
        let store = store_at(&path);

        assert!(matches!(store.load().unwrap(), ConfigLoadResult::Missing));
        assert!(!path.exists());
    }

    #[test]
    fn save_and_load_round_trip_preserves_schema() {
        let dir = TempDir::new();
        let path = dir.join("nested/config.json");
        let store = store_at(&path);
        let config = sample_config();

        store.save(&config).unwrap();

        let ConfigLoadResult::Found(loaded) = store.load().unwrap() else {
            panic!("expected saved config to load");
        };
        assert_eq!(loaded, config);

        let raw = fs::read_to_string(&path).unwrap();
        let value: serde_json::Value = serde_json::from_str(&raw).unwrap();
        assert_eq!(value["api_key"], "api-key");
        assert_eq!(value["default_username"], "tester");
        assert_eq!(value["storage_format"], "Json");
    }

    #[test]
    fn load_reads_existing_json_format() {
        let dir = TempDir::new();
        let path = dir.join("config.json");
        fs::write(
            &path,
            r#"{"api_key":"secret-key","default_username":"tester","storage_format":"Csv"}"#,
        )
        .unwrap();

        let ConfigLoadResult::Found(config) = store_at(&path).load().unwrap() else {
            panic!("expected existing config to load");
        };
        assert_eq!(
            config,
            Config::new(
                "secret-key".to_string(),
                "tester".to_string(),
                StorageFormat::Csv
            )
        );
    }

    #[test]
    fn load_reports_invalid_config() {
        let dir = TempDir::new();
        let path = dir.join("config.json");
        fs::write(&path, "not json").unwrap();

        assert!(matches!(
            store_at(&path).load().unwrap(),
            ConfigLoadResult::Invalid
        ));
    }

    #[test]
    fn delete_removes_saved_config() {
        let dir = TempDir::new();
        let path = dir.join("config.json");
        let store = store_at(&path);
        store.save(&sample_config()).unwrap();

        store.delete().unwrap();

        assert!(matches!(store.load().unwrap(), ConfigLoadResult::Missing));
    }
}
