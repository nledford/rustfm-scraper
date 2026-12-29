use anyhow::{Context, Result};
use jiff::Timestamp;
use jiff::tz::TimeZone;
use serde::{Deserialize, Serialize};

use crate::domain::Scrobble;
use crate::models::recent_tracks::Track;

/// The persisted representation of a scrobble.
///
/// This stays in the storage layer so the domain model does not depend on
/// serde, CSV, or the local system time zone.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ScrobbleRecord {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub loved: bool,
    pub datetime_local: String,
    pub timestamp_utc: i64,
    #[serde(default)]
    pub mbid: Option<String>,
}

impl ScrobbleRecord {
    pub fn from_scrobble(scrobble: &Scrobble) -> Result<Self> {
        Ok(Self {
            title: scrobble.title.clone(),
            artist: scrobble.artist.clone(),
            album: scrobble.album.clone(),
            loved: scrobble.loved,
            datetime_local: format_local_timestamp(scrobble.timestamp_utc)?,
            timestamp_utc: scrobble.timestamp_utc,
            mbid: scrobble.mbid.clone(),
        })
    }

    pub fn into_scrobble(self) -> Result<Scrobble> {
        let local_instant: Timestamp = self
            .datetime_local
            .parse()
            .with_context(|| format!("Invalid datetime_local `{}`", self.datetime_local))?;
        let local_date = local_instant.to_zoned_datetime(TimeZone::system()).date();

        Ok(Scrobble {
            title: self.title,
            artist: self.artist,
            album: self.album,
            loved: self.loved,
            timestamp_utc: self.timestamp_utc,
            local_date,
            mbid: self.mbid,
        })
    }
}

pub fn scrobble_from_track(track: &Track) -> Result<Scrobble> {
    let timestamp_utc = track.date().time_stamp();
    let local_date = crate::domain::time::local_date(timestamp_utc, &TimeZone::system())
        .context("Invalid scrobble timestamp")?;

    Ok(Scrobble {
        title: track.name.clone(),
        artist: track.artist.name.clone(),
        album: track.album.text.clone(),
        loved: track.loved(),
        timestamp_utc,
        local_date,
        mbid: (!track.mbid.is_empty()).then(|| track.mbid.clone()),
    })
}

fn format_local_timestamp(timestamp_utc: i64) -> Result<String> {
    let timestamp = Timestamp::from_second(timestamp_utc).context("Invalid scrobble timestamp")?;
    let zoned = timestamp.to_zoned_datetime(TimeZone::system());
    Ok(zoned.strftime("%Y-%m-%dT%H:%M:%S%.f%:z").to_string())
}
