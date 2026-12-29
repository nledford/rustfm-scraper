use anyhow::{Context, Result};

use crate::domain::{Scrobble, ScrobbleSeed, UserProfile};
use crate::infrastructure::lastfm::dto::recent_tracks::Track;
use crate::infrastructure::lastfm::dto::user::User;

/// Maps a Last.fm track payload into a domain scrobble.
pub fn scrobble_from_track(track: &Track, fetched_at_utc: i64) -> Result<Scrobble> {
    let date = track
        .date()
        .context("Last.fm returned a track without a scrobble date")?;
    let timestamp_utc = date.time_stamp()?;
    let loved = track.loved()?;
    let album = (!track.album.text.trim().is_empty()).then(|| track.album.text.clone());

    Scrobble::new(ScrobbleSeed {
        title: track.name.clone(),
        artist: track.artist.name.clone(),
        album,
        track_mbid: Some(track.mbid.clone()),
        artist_mbid: Some(track.artist.mbid.clone()),
        album_mbid: Some(track.album.mbid.clone()),
        track_url: track.url.clone(),
        artist_url: track.artist.url.clone(),
        album_url: None,
        loved,
        loved_observed_at: loved.map(|_| fetched_at_utc),
        timestamp_utc,
        source: "lastfm".into(),
        fetched_at_utc,
    })
    .map_err(Into::into)
}

/// Maps a Last.fm user payload into a domain user profile.
pub fn user_profile_from_user(user: User) -> Result<UserProfile> {
    let name = user.name.trim().to_string();
    if name.is_empty() {
        anyhow::bail!("Last.fm returned an empty username");
    }
    let play_count: i32 = user
        .play_count
        .trim()
        .parse()
        .context("Last.fm returned an invalid play count")?;
    if play_count < 0 {
        anyhow::bail!("Last.fm returned a negative play count");
    }
    let profile_url = user
        .url
        .as_deref()
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(str::to_string);
    let registered_at = match user
        .registered
        .as_ref()
        .map(|registered| registered.unixtime.trim())
    {
        None | Some("") => None,
        Some(value) => {
            let parsed: i64 = value
                .parse()
                .context("Last.fm returned an invalid registration timestamp")?;
            if parsed < 0 {
                anyhow::bail!("Last.fm returned a negative registration timestamp");
            }
            Some(parsed)
        }
    };

    Ok(UserProfile {
        lastfm_id: user
            .id
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(str::to_string),
        name,
        play_count,
        profile_url,
        registered_at,
    })
}
