use anyhow::{Context, Result};
use serde::Deserialize;

#[derive(Debug, Deserialize)]
pub struct RecentTracksResponse {
    #[serde(rename = "recenttracks")]
    pub recent_tracks: RecentTracks,
}

#[derive(Debug, Deserialize)]
pub struct RecentTracks {
    #[serde(rename = "@attr")]
    pub attr: Attr,
    #[serde(rename = "track", default)]
    pub tracks: Vec<Track>,
}

#[derive(Debug, Deserialize, Default)]
pub struct Attr {
    #[serde(default)]
    page: String,
    #[serde(rename = "perPage", default)]
    per_page: String,
    #[serde(rename = "user", default)]
    _user: String,
    #[serde(default)]
    total: String,
    #[serde(rename = "totalPages", default)]
    total_pages: String,
}

impl Attr {
    pub fn page(&self) -> Result<i32> {
        parse_i32(&self.page, "page").map(|value| value.max(0))
    }

    pub fn per_page(&self) -> Result<i32> {
        parse_i32(&self.per_page, "perPage").map(|value| value.clamp(0, 200))
    }

    pub fn total_tracks(&self) -> Result<i64> {
        self.total
            .parse()
            .context("Last.fm returned an invalid total track count")
    }

    pub fn total_pages(&self) -> Result<i32> {
        parse_i32(&self.total_pages, "totalPages").map(|value| value.max(0))
    }
}

fn parse_i32(value: &str, field: &str) -> Result<i32> {
    value
        .parse()
        .with_context(|| format!("Last.fm returned an invalid {field} value"))
}

#[derive(Clone, Debug, Deserialize)]
pub struct Track {
    #[serde(rename = "@attr", default)]
    pub attr: Option<TrackAttr>,
    #[serde(default)]
    pub artist: Artist,
    #[serde(default)]
    pub album: Album,
    #[serde(default)]
    pub date: Option<Date>,
    pub name: String,
    #[serde(default)]
    pub mbid: String,
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub loved: Option<String>,
}

impl Track {
    pub fn loved(&self) -> Result<Option<bool>> {
        match self.loved.as_deref().map(str::trim) {
            None | Some("") => Ok(None),
            Some("1") => Ok(Some(true)),
            Some("0") => Ok(Some(false)),
            Some(other) => anyhow::bail!("Last.fm returned an invalid loved value `{other}`"),
        }
    }

    pub fn now_playing(&self) -> bool {
        match &self.attr {
            Some(attr) => attr.now_playing == "true",
            None => false,
        }
    }

    pub fn date(&self) -> Option<&Date> {
        self.date.as_ref()
    }
}

#[derive(Clone, Debug, Deserialize, Default)]
pub struct TrackAttr {
    #[serde(rename = "nowplaying", default)]
    now_playing: String,
}

#[derive(Clone, Debug, Deserialize, Default)]
pub struct Artist {
    #[serde(default)]
    pub url: Option<String>,
    #[serde(default)]
    pub mbid: String,
    #[serde(default)]
    pub name: String,
}

#[derive(Clone, Debug, Deserialize, Default)]
pub struct Album {
    #[serde(default)]
    pub mbid: String,
    #[serde(rename = "#text", default)]
    pub text: String,
}

#[derive(Clone, Debug, Deserialize)]
pub struct Date {
    uts: String,
    #[serde(rename = "#text", default)]
    _text: String,
}

impl Date {
    pub fn time_stamp(&self) -> Result<i64> {
        self.uts
            .parse()
            .context("Last.fm returned an invalid scrobble timestamp")
    }
}
