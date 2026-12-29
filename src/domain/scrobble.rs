use crate::domain::error::DomainError;
use crate::domain::identity::{ScrobbleIdentity, TrackIdentity};
use crate::domain::normalize::{normalize_mbid, optional_text, text_key};

/// Validated input used to construct a [`Scrobble`].
#[derive(Clone, Debug)]
pub struct ScrobbleSeed {
    pub title: String,
    pub artist: String,
    pub album: Option<String>,
    pub track_mbid: Option<String>,
    pub artist_mbid: Option<String>,
    pub album_mbid: Option<String>,
    pub track_url: Option<String>,
    pub artist_url: Option<String>,
    pub album_url: Option<String>,
    pub loved: Option<bool>,
    pub loved_observed_at: Option<i64>,
    pub timestamp_utc: i64,
    pub source: String,
    pub fetched_at_utc: i64,
}

/// A validated listening event in the domain.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Scrobble {
    title: String,
    artist: String,
    album: Option<String>,
    track_mbid: Option<String>,
    artist_mbid: Option<String>,
    album_mbid: Option<String>,
    track_url: Option<String>,
    artist_url: Option<String>,
    album_url: Option<String>,
    loved: Option<bool>,
    loved_observed_at: Option<i64>,
    timestamp_utc: i64,
    source: String,
    fetched_at_utc: i64,
}

impl Scrobble {
    pub fn new(seed: ScrobbleSeed) -> Result<Self, DomainError> {
        let title = seed.title.trim().to_string();
        if title.is_empty() {
            return Err(DomainError::EmptyTitle);
        }
        let artist = seed.artist.trim().to_string();
        if artist.is_empty() {
            return Err(DomainError::EmptyArtist);
        }
        if seed.timestamp_utc < 0 {
            return Err(DomainError::InvalidTimestamp(seed.timestamp_utc));
        }
        if seed.fetched_at_utc < 0 {
            return Err(DomainError::InvalidFetchedAt(seed.fetched_at_utc));
        }
        let source = seed.source.trim().to_string();
        if source != "lastfm" && source != "import" {
            return Err(DomainError::InvalidSource);
        }
        if seed.loved.is_some() != seed.loved_observed_at.is_some() {
            return Err(DomainError::InvalidLovedObservation);
        }
        if let Some(observed_at) = seed.loved_observed_at
            && observed_at < 0
        {
            return Err(DomainError::InvalidTimestamp(observed_at));
        }

        Ok(Self {
            title,
            artist,
            album: seed.album.as_deref().and_then(optional_text),
            track_mbid: normalize_optional_mbid(seed.track_mbid.as_deref())?,
            artist_mbid: normalize_optional_mbid(seed.artist_mbid.as_deref())?,
            album_mbid: normalize_optional_mbid(seed.album_mbid.as_deref())?,
            track_url: seed.track_url.as_deref().and_then(optional_text),
            artist_url: seed.artist_url.as_deref().and_then(optional_text),
            album_url: seed.album_url.as_deref().and_then(optional_text),
            loved: seed.loved,
            loved_observed_at: seed.loved_observed_at,
            timestamp_utc: seed.timestamp_utc,
            source,
            fetched_at_utc: seed.fetched_at_utc,
        })
    }

    pub fn title(&self) -> &str {
        &self.title
    }

    pub fn artist(&self) -> &str {
        &self.artist
    }

    pub fn album(&self) -> Option<&str> {
        self.album.as_deref()
    }

    pub fn track_mbid(&self) -> Option<&str> {
        self.track_mbid.as_deref()
    }

    pub fn artist_mbid(&self) -> Option<&str> {
        self.artist_mbid.as_deref()
    }

    pub fn album_mbid(&self) -> Option<&str> {
        self.album_mbid.as_deref()
    }

    pub fn track_url(&self) -> Option<&str> {
        self.track_url.as_deref()
    }

    pub fn artist_url(&self) -> Option<&str> {
        self.artist_url.as_deref()
    }

    pub fn album_url(&self) -> Option<&str> {
        self.album_url.as_deref()
    }

    pub fn loved(&self) -> Option<bool> {
        self.loved
    }

    pub fn loved_observed_at(&self) -> Option<i64> {
        self.loved_observed_at
    }

    pub fn timestamp_utc(&self) -> i64 {
        self.timestamp_utc
    }

    pub fn source(&self) -> &str {
        &self.source
    }

    pub fn fetched_at_utc(&self) -> i64 {
        self.fetched_at_utc
    }

    pub fn artist_key(&self) -> String {
        text_key(&self.artist)
    }

    pub fn album_key(&self) -> Option<String> {
        self.album.as_deref().map(text_key)
    }

    pub fn title_key(&self) -> String {
        text_key(&self.title)
    }

    pub fn track_identity(&self) -> TrackIdentity {
        match self.track_mbid.as_deref() {
            Some(mbid) => TrackIdentity::Mbid(mbid.to_string()),
            None => TrackIdentity::Fallback {
                artist_key: self.artist_key(),
                album_key: self.album_key(),
                title_key: self.title_key(),
            },
        }
    }

    pub fn identity(&self) -> ScrobbleIdentity {
        ScrobbleIdentity {
            track: self.track_identity(),
            timestamp_utc: self.timestamp_utc,
        }
    }

    pub fn song_artist(&self) -> String {
        format!("{} - {}", self.title, self.artist)
    }

    pub fn artist_album(&self) -> String {
        format!("{} - {}", self.artist, self.album.as_deref().unwrap_or(""))
    }

    pub fn combined_title(&self) -> String {
        format!(
            "{} - {} - {}",
            self.title,
            self.artist,
            self.album.as_deref().unwrap_or("")
        )
    }
}

fn normalize_optional_mbid(value: Option<&str>) -> Result<Option<String>, DomainError> {
    match value {
        Some(value) => normalize_mbid(value),
        None => Ok(None),
    }
}
