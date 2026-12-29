use anyhow::Result;

use crate::application::config::Config;

/// Outcome of reading the persisted configuration.
pub enum ConfigLoadResult {
    /// A readable configuration was found.
    Found(Config),
    /// No configuration file exists yet.
    Missing,
    /// A configuration file exists but could not be parsed.
    Invalid,
}

/// Persists the application's configuration independently of user interaction.
pub trait ConfigStore: Send + Sync {
    /// Reads the stored configuration without prompting or creating one.
    fn load(&self) -> Result<ConfigLoadResult>;

    /// Writes `config`, replacing any existing configuration.
    fn save(&self, config: &Config) -> Result<()>;

    /// Removes the stored configuration.
    fn delete(&self) -> Result<()>;
}
