use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

use jiff::civil::Date;

/// A saved listening event in the domain.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub struct Scrobble {
    pub title: String,
    pub artist: String,
    pub album: String,
    pub loved: bool,
    pub timestamp_utc: i64,
    pub local_date: Date,
    pub mbid: Option<String>,
}

impl Scrobble {
    pub fn date(&self) -> Date {
        self.local_date
    }

    pub fn month_year(&self) -> String {
        self.local_date.strftime("%B-%Y").to_string()
    }

    pub fn song_artist(&self) -> String {
        format!("{} - {}", self.title, self.artist)
    }

    pub fn artist_album(&self) -> String {
        format!("{} - {}", self.artist, self.album)
    }

    pub fn combined_title(&self) -> String {
        format!("{} - {} - {}", self.title, self.artist, self.album)
    }

    pub fn calculate_hash(&self) -> u64 {
        let mut hasher = DefaultHasher::new();
        self.hash(&mut hasher);
        hasher.finish()
    }
}
