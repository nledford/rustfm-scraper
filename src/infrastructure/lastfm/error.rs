use std::fmt;

/// Typed Last.fm API failure preserving the API error code.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LastFmApiError {
    pub code: i32,
    pub message: String,
}

impl LastFmApiError {
    /// Transient errors that may succeed after backoff/retry.
    pub fn is_retryable(&self) -> bool {
        matches!(self.code, 8 | 11 | 16 | 29)
    }

    /// Fatal authentication/entitlement/deprecation errors.
    pub fn is_fatal(&self) -> bool {
        matches!(self.code, 10 | 26 | 27 | 32 | 33)
    }
}

impl fmt::Display for LastFmApiError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Last.fm API error {}: {}", self.code, self.message)
    }
}

impl std::error::Error for LastFmApiError {}
