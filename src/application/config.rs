use serde::{Deserialize, Serialize};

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
