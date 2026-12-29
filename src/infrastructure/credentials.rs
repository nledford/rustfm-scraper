use anyhow::{Context, Result, bail};
use keyring::Entry;

use crate::application::ports::CredentialStore;

const KEYRING_SERVICE: &str = "rustfm-scraper";

/// Reads destination credentials from environment variables.
///
/// Environment variables are suitable for non-interactive use and tests; the
/// credential port also has an OS keyring adapter for interactive use.
#[derive(Debug, Default, Clone, Copy)]
pub struct EnvCredentialStore;

impl EnvCredentialStore {
    pub fn new() -> Self {
        Self
    }
}

impl CredentialStore for EnvCredentialStore {
    fn get(&self, key: &str) -> Result<Option<String>> {
        Ok(std::env::var(key)
            .ok()
            .filter(|value| !value.trim().is_empty()))
    }

    fn set(&self, _key: &str, _value: &str) -> Result<()> {
        bail!("environment credential storage is read-only")
    }

    fn delete(&self, _key: &str) -> Result<()> {
        bail!("environment credential storage is read-only")
    }
}

/// Stores secrets in the OS credential store.
///
/// Secrets are keyed by `rustfm-scraper` + key and never written to SQLite,
/// config files, or logs. Callers should use [`CredentialStore::get`] only to
/// retrieve the value needed for a request and should redact it from errors.
#[derive(Debug, Clone, Copy, Default)]
pub struct KeyringCredentialStore;

impl KeyringCredentialStore {
    pub fn new() -> Self {
        Self
    }

    fn entry(key: &str) -> Result<Entry> {
        if key.trim().is_empty() {
            bail!("credential key must not be empty");
        }
        Entry::new(KEYRING_SERVICE, key).context("failed to open OS keyring entry")
    }
}

impl CredentialStore for KeyringCredentialStore {
    fn get(&self, key: &str) -> Result<Option<String>> {
        match Self::entry(key)?.get_password() {
            Ok(value) => Ok(Some(value)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(err) => Err(err).context("failed to read credential from OS keyring"),
        }
    }

    fn set(&self, key: &str, value: &str) -> Result<()> {
        Self::entry(key)?
            .set_password(value)
            .context("failed to store credential in OS keyring")
    }

    fn delete(&self, key: &str) -> Result<()> {
        match Self::entry(key)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(err) => Err(err).context("failed to delete credential from OS keyring"),
        }
    }
}
