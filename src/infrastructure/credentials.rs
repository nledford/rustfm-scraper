use anyhow::{Result, bail};

use crate::application::ports::CredentialStore;

/// Reads destination credentials from environment variables.
///
/// Environment variables are suitable for non-interactive use and tests; the
/// credential port can later gain an OS keyring adapter without changing the
/// application or destination code.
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
