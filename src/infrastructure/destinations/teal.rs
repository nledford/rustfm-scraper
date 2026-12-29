use std::collections::HashMap;
use std::time::Duration;

use anyhow::{Context, Result, bail};
use async_trait::async_trait;
use jiff::Timestamp;
use reqwest::Url;
use serde::Serialize;

use crate::application::export::ExportItem;
use crate::application::ports::{
    BatchReceipt, Destination, DestinationDescriptor, DestinationError, DestinationRunContext,
    ExportStatus,
};

const USER_AGENT: &str = concat!("rustfm-scraper/", env!("CARGO_PKG_VERSION"));
pub(crate) const COLLECTION: &str = "fm.teal.feed.play";
const TEAL_MAX_ATTEMPTS: u32 = 5;
const TID_ALPHABET: &[u8; 32] = b"234567abcdefghijklmnopqrstuvwxyz";

#[derive(Serialize)]
struct PutRecordRequest {
    repo: String,
    collection: &'static str,
    rkey: String,
    record: TealPlay,
}

#[derive(Debug, Serialize)]
pub(crate) struct TealPlay {
    #[serde(rename = "trackName")]
    track_name: String,
    #[serde(rename = "recordingMbId", skip_serializing_if = "Option::is_none")]
    recording_mbid: Option<String>,
    #[serde(rename = "releaseName", skip_serializing_if = "Option::is_none")]
    release_name: Option<String>,
    #[serde(rename = "releaseMbId", skip_serializing_if = "Option::is_none")]
    release_mbid: Option<String>,
    artists: Vec<TealArtist>,
    #[serde(rename = "playedTime")]
    played_time: String,
    #[serde(rename = "submissionClientAgent")]
    submission_client_agent: String,
    #[serde(rename = "musicServiceUri")]
    music_service_uri: String,
    #[serde(rename = "originUri", skip_serializing_if = "Option::is_none")]
    origin_uri: Option<String>,
}

#[derive(Debug, Serialize)]
struct TealArtist {
    #[serde(rename = "artistName")]
    artist_name: String,
    #[serde(rename = "artistMbId", skip_serializing_if = "Option::is_none")]
    artist_mbid: Option<String>,
}

fn mbid_uri(value: Option<&str>) -> Option<String> {
    value.map(|value| format!("mbid:{value}"))
}

pub(crate) fn teal_play(item: &ExportItem) -> Result<TealPlay, DestinationError> {
    let listen = &item.listen;
    let played_time = Timestamp::from_second(listen.timestamp_utc)
        .map_err(|err| DestinationError::new("timestamp", err.to_string(), false))?
        .to_string();
    Ok(TealPlay {
        track_name: listen.title.clone(),
        recording_mbid: mbid_uri(listen.track_mbid.as_deref()),
        release_name: listen.album.clone(),
        release_mbid: mbid_uri(listen.album_mbid.as_deref()),
        artists: vec![TealArtist {
            artist_name: listen.artist.clone(),
            artist_mbid: mbid_uri(listen.artist_mbid.as_deref()),
        }],
        played_time,
        submission_client_agent: USER_AGENT.to_string(),
        music_service_uri: "https://www.last.fm/".to_string(),
        origin_uri: listen.track_url.clone(),
    })
}

fn fnv1a(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf29ce484222325_u64;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

/// Deterministic, collision-resistant TID-shaped record key for one source scrobble.
///
/// TIDs are 13 base32-sortable characters: the first character is restricted to
/// the 16-value range `[234567abcdefghij]`; the remaining 12 consume 5 bits each.
pub(crate) fn deterministic_rkey(item: &ExportItem) -> String {
    let listen = &item.listen;
    let identity = format!(
        "{}\u{1f}{}\u{1f}{}\u{1f}{}\u{1f}{}",
        listen.timestamp_utc,
        listen.track_mbid.as_deref().unwrap_or(""),
        listen.artist.trim().to_lowercase(),
        listen.album.as_deref().unwrap_or("").trim().to_lowercase(),
        listen.title.trim().to_lowercase(),
    );
    let value = fnv1a(identity.as_bytes());
    let mut key = String::with_capacity(13);
    key.push(TID_ALPHABET[((value >> 60) & 0x0f) as usize] as char);
    for index in 0..12 {
        let shift = 55 - index * 5;
        key.push(TID_ALPHABET[((value >> shift) & 0x1f) as usize] as char);
    }
    key
}

/// Publishes `fm.teal.feed.play` records directly to an ATProto PDS.
///
/// Each record uses `com.atproto.repo.putRecord`, which is create-or-update and
/// therefore idempotent for deterministic record keys.
pub struct TealDestination {
    pds_url: Url,
    did: String,
    access_token: String,
    client: reqwest::Client,
}

impl TealDestination {
    pub fn new(
        pds_url: &str,
        did: impl Into<String>,
        access_token: impl Into<String>,
    ) -> Result<Self> {
        let pds_url = Url::parse(pds_url).context("Invalid teal.fm PDS URL")?;
        if !matches!(pds_url.scheme(), "http" | "https") {
            bail!("teal.fm PDS URL must use http or https");
        }
        if !pds_url.username().is_empty()
            || pds_url.password().is_some()
            || pds_url.query().is_some()
            || pds_url.fragment().is_some()
        {
            bail!("teal.fm PDS URL must not contain userinfo, query parameters, or fragments");
        }
        let did = did.into();
        if did.trim().is_empty() {
            bail!("teal.fm DID must not be empty");
        }
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(30))
            .user_agent(USER_AGENT)
            .build()
            .context("Error building teal.fm HTTP client")?;
        Ok(Self {
            pds_url,
            did,
            access_token: access_token.into(),
            client,
        })
    }

    fn account_key(&self) -> String {
        format!(
            "{}:{}",
            self.did,
            self.pds_url.origin().ascii_serialization()
        )
    }

    fn redact(&self, message: &str) -> String {
        if self.access_token.is_empty() {
            message.to_string()
        } else {
            message.replace(&self.access_token, "[REDACTED]")
        }
    }

    async fn post_record(&self, request: &PutRecordRequest) -> Result<(), DestinationError> {
        let mut base = self.pds_url.clone();
        if !base.path().ends_with('/') {
            base.set_path(&format!("{}/", base.path()));
        }
        let url = base
            .join("xrpc/com.atproto.repo.putRecord")
            .map_err(|err| DestinationError::new("url", self.redact(&err.to_string()), false))?;
        let mut last_error = None;
        for attempt in 0..TEAL_MAX_ATTEMPTS {
            let response = self
                .client
                .post(url.clone())
                .header("Authorization", format!("Bearer {}", self.access_token))
                .json(request)
                .send()
                .await
                .map_err(|err| {
                    DestinationError::new("transport", self.redact(&err.to_string()), true)
                });
            let response = match response {
                Ok(response) => response,
                Err(err) if attempt + 1 < TEAL_MAX_ATTEMPTS => {
                    last_error = Some(err);
                    tokio::time::sleep(Duration::from_millis(100 * (attempt as u64 + 1))).await;
                    continue;
                }
                Err(err) => return Err(err),
            };
            let status = response.status();
            if status.is_success() {
                return Ok(());
            }
            let retry_after = retry_after(response.headers());
            let body = response
                .text()
                .await
                .unwrap_or_default()
                .chars()
                .take(300)
                .collect::<String>();
            let message = self.redact(&format!("teal.fm PDS returned HTTP {status}: {body}"));
            let error = DestinationError::new(
                format!("http_{}", status.as_u16()),
                message,
                status.as_u16() == 429 || status.is_server_error(),
            );
            if error.retryable && attempt + 1 < TEAL_MAX_ATTEMPTS {
                last_error = Some(error);
                let delay = retry_after
                    .unwrap_or_else(|| Duration::from_millis(100 * (attempt as u64 + 1)));
                tokio::time::sleep(delay).await;
                continue;
            }
            return Err(error);
        }
        Err(last_error
            .unwrap_or_else(|| DestinationError::new("transport", "teal.fm request failed", true)))
    }
}

fn retry_after(headers: &reqwest::header::HeaderMap) -> Option<Duration> {
    let value = headers.get(reqwest::header::RETRY_AFTER)?.to_str().ok()?;
    if let Ok(seconds) = value.trim().parse::<u64>() {
        return Some(Duration::from_secs(seconds.min(300)));
    }
    httpdate::parse_http_date(value).ok().and_then(|when| {
        when.duration_since(std::time::SystemTime::now())
            .ok()
            .map(|duration| duration.min(Duration::from_secs(300)))
    })
}

#[async_trait(?Send)]
impl Destination for TealDestination {
    fn descriptor(&self) -> DestinationDescriptor {
        DestinationDescriptor {
            id: "teal".to_string(),
            display_name: "teal.fm (ATProto)".to_string(),
            account_key: self.account_key(),
            batch_size: 200,
            public: true,
        }
    }

    async fn begin(&self, context: &DestinationRunContext) -> Result<()> {
        if !context.dry_run && self.access_token.trim().is_empty() {
            bail!("teal.fm access token is required");
        }
        Ok(())
    }

    async fn write_batch(&self, items: &[ExportItem]) -> Result<BatchReceipt, DestinationError> {
        if items.is_empty() {
            return Ok(BatchReceipt::default());
        }
        let mut remote_keys = HashMap::new();
        for item in items {
            let rkey = deterministic_rkey(item);
            self.post_record(&PutRecordRequest {
                repo: self.did.clone(),
                collection: COLLECTION,
                rkey: rkey.clone(),
                record: teal_play(item)?,
            })
            .await?;
            remote_keys.insert(item.source_id, rkey);
        }
        Ok(BatchReceipt {
            accepted: items.iter().map(|item| item.source_id).collect(),
            remote_keys,
            failures: Vec::new(),
        })
    }

    async fn finish(&self, _context: &DestinationRunContext, _status: ExportStatus) -> Result<()> {
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;
    use crate::application::export::PortableListen;

    fn listen(
        timestamp_utc: i64,
        title: String,
        artist: String,
        mbid: Option<String>,
    ) -> ExportItem {
        ExportItem {
            source_id: 1,
            listen: PortableListen {
                title,
                artist,
                album: Some("Album".into()),
                track_mbid: mbid,
                artist_mbid: None,
                album_mbid: None,
                track_url: None,
                artist_url: None,
                album_url: None,
                timestamp_utc,
                source: "lastfm".into(),
                fetched_at_utc: 1,
            },
        }
    }

    #[test]
    fn redact_hides_access_token() {
        let destination =
            TealDestination::new("http://127.0.0.1:1", "did:plc:test", "super-secret-token")
                .unwrap();
        let redacted =
            destination.redact("failed with super-secret-token and Bearer super-secret-token");
        assert!(!redacted.contains("super-secret-token"));
        assert!(redacted.contains("[REDACTED]"));
    }

    proptest! {
        #[test]
        fn deterministic_keys_are_valid_tids_and_stable(
            timestamp_utc in 0_i64..4_000_000_000,
            title in "[A-Za-z][A-Za-z0-9 ]{0,24}",
            artist in "[A-Za-z][A-Za-z0-9 ]{0,20}",
            mbid in prop::option::of("[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}"),
        ) {
            let item = listen(timestamp_utc, title, artist, mbid);
            let key = deterministic_rkey(&item);
            prop_assert_eq!(key.len(), 13);
            prop_assert!("234567abcdefghij".contains(key.chars().next().unwrap()));
            prop_assert!(key.chars().all(|c| "234567abcdefghijklmnopqrstuvwxyz".contains(c)));
            prop_assert_eq!(deterministic_rkey(&item), key);
        }
    }
}
