use anyhow::{Context, Result};
use jiff::tz::TimeZone;

use crate::domain::{Scrobble, UserProfile};
use crate::infrastructure::lastfm::dto::recent_tracks::Track;
use crate::infrastructure::lastfm::dto::user::User;

/// Maps a Last.fm track payload into a domain scrobble using the system time zone.
pub fn scrobble_from_track(track: &Track) -> Result<Scrobble> {
    scrobble_from_track_in_time_zone(track, &TimeZone::system())
}

/// Maps a Last.fm track payload into a domain scrobble using the supplied time zone.
pub fn scrobble_from_track_in_time_zone(track: &Track, time_zone: &TimeZone) -> Result<Scrobble> {
    let date = track
        .date()
        .context("Last.fm returned a track without a scrobble date")?;
    let timestamp_utc = date.time_stamp()?;
    let local_date = crate::domain::time::local_date(timestamp_utc, time_zone)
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

/// Maps a Last.fm user payload into a domain user profile.
pub fn user_profile_from_user(user: User) -> Result<UserProfile> {
    let play_count = user
        .play_count
        .parse()
        .context("Last.fm returned an invalid play count")?;

    Ok(UserProfile {
        name: user.name,
        play_count,
    })
}
