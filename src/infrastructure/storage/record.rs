use anyhow::{Context, Result, bail};
use jiff::Timestamp;
use serde::{Deserialize, Serialize};

use crate::domain::{Scrobble, ScrobbleSeed};

pub const EXPORT_SCHEMA_VERSION: u32 = 1;

/// Versioned persisted/export representation of a scrobble.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ScrobbleRecord {
    pub schema_version: u32,
    pub timestamp_utc: i64,
    pub title: String,
    pub artist: String,
    pub album: Option<String>,
    pub track_mbid: Option<String>,
    pub artist_mbid: Option<String>,
    pub album_mbid: Option<String>,
    pub track_url: Option<String>,
    pub artist_url: Option<String>,
    pub album_url: Option<String>,
    pub track_loved: Option<bool>,
    pub track_loved_observed_at_utc: Option<String>,
    pub source: String,
    pub fetched_at_utc: String,
}

impl ScrobbleRecord {
    pub fn from_scrobble(scrobble: &Scrobble) -> Result<Self> {
        Ok(Self {
            schema_version: EXPORT_SCHEMA_VERSION,
            timestamp_utc: scrobble.timestamp_utc(),
            title: scrobble.title().to_string(),
            artist: scrobble.artist().to_string(),
            album: scrobble.album().map(str::to_string),
            track_mbid: scrobble.track_mbid().map(str::to_string),
            artist_mbid: scrobble.artist_mbid().map(str::to_string),
            album_mbid: scrobble.album_mbid().map(str::to_string),
            track_url: scrobble.track_url().map(str::to_string),
            artist_url: scrobble.artist_url().map(str::to_string),
            album_url: scrobble.album_url().map(str::to_string),
            track_loved: scrobble.loved(),
            track_loved_observed_at_utc: scrobble
                .loved_observed_at()
                .map(format_timestamp_utc)
                .transpose()?,
            source: scrobble.source().to_string(),
            fetched_at_utc: format_timestamp_utc(scrobble.fetched_at_utc())?,
        })
    }

    pub fn into_scrobble(self) -> Result<Scrobble> {
        if self.schema_version != EXPORT_SCHEMA_VERSION {
            bail!(
                "unsupported export schema version {} (expected {})",
                self.schema_version,
                EXPORT_SCHEMA_VERSION
            );
        }
        let loved_observed_at = self
            .track_loved_observed_at_utc
            .as_deref()
            .map(parse_timestamp_utc)
            .transpose()?;
        let fetched_at_utc = parse_timestamp_utc(&self.fetched_at_utc)?;

        Scrobble::new(ScrobbleSeed {
            title: self.title,
            artist: self.artist,
            album: self.album,
            track_mbid: self.track_mbid,
            artist_mbid: self.artist_mbid,
            album_mbid: self.album_mbid,
            track_url: self.track_url,
            artist_url: self.artist_url,
            album_url: self.album_url,
            loved: self.track_loved,
            loved_observed_at,
            timestamp_utc: self.timestamp_utc,
            source: self.source,
            fetched_at_utc,
        })
        .map_err(Into::into)
    }
}

pub fn format_timestamp_utc(timestamp_utc: i64) -> Result<String> {
    let timestamp = Timestamp::from_second(timestamp_utc).context("Invalid UTC timestamp")?;
    Ok(timestamp.to_string())
}

pub fn parse_timestamp_utc(value: &str) -> Result<i64> {
    let timestamp: Timestamp = value
        .parse()
        .with_context(|| format!("Invalid UTC timestamp `{value}`"))?;
    Ok(timestamp.as_second())
}

pub const ATTRIBUTION_NOTICE: &str = "Data provided by Last.fm (https://www.last.fm). Use of this data is subject to the Last.fm API Terms of Service (https://www.last.fm/api/tos).\n";

pub fn write_attribution_notice(data_dir: &std::path::Path) -> Result<()> {
    let path = data_dir.join("rustfm-scraper.NOTICE.txt");
    crate::infrastructure::fs::write_atomic(&path, |file| {
        use std::io::Write;
        file.write_all(ATTRIBUTION_NOTICE.as_bytes())?;
        Ok(())
    })
}
