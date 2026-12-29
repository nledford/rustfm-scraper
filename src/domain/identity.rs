/// Pure domain identity for a track, independent of storage IDs.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum TrackIdentity {
    Mbid(String),
    Fallback {
        artist_key: String,
        album_key: Option<String>,
        title_key: String,
    },
}

/// Pure domain identity for a listening event.
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct ScrobbleIdentity {
    pub track: TrackIdentity,
    pub timestamp_utc: i64,
}
