use std::fmt;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum DomainError {
    EmptyTitle,
    EmptyArtist,
    InvalidTimestamp(i64),
    InvalidFetchedAt(i64),
    InvalidMbid(String),
    InvalidSource,
    InvalidLovedObservation,
    InvalidDate(i64),
}

impl fmt::Display for DomainError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::EmptyTitle => write!(f, "scrobble title cannot be empty"),
            Self::EmptyArtist => write!(f, "scrobble artist cannot be empty"),
            Self::InvalidTimestamp(value) => write!(f, "invalid scrobble timestamp: {value}"),
            Self::InvalidFetchedAt(value) => write!(f, "invalid fetch timestamp: {value}"),
            Self::InvalidMbid(value) => write!(f, "invalid MusicBrainz ID: {value}"),
            Self::InvalidSource => write!(f, "scrobble source cannot be empty"),
            Self::InvalidLovedObservation => {
                write!(f, "loved state and loved observation timestamp must agree")
            }
            Self::InvalidDate(value) => write!(f, "invalid scrobble date: {value}"),
        }
    }
}

impl std::error::Error for DomainError {}
