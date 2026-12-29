use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering};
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
use crate::infrastructure::fs::write_atomic;

const USER_AGENT: &str = concat!("rustfm-scraper/", env!("CARGO_PKG_VERSION"));
const KOITO_MAX_ATTEMPTS: u32 = 5;
static NEXT_FILE: AtomicU64 = AtomicU64::new(0);

#[derive(Serialize)]
struct KoitoExport {
    version: String,
    exported_at: String,
    user: String,
    listens: Vec<KoitoListen>,
}

#[derive(Serialize)]
struct KoitoListen {
    listened_at: String,
    client: String,
    track: KoitoTrack,
    album: KoitoAlbum,
    artists: Vec<KoitoArtist>,
}

#[derive(Serialize)]
struct KoitoTrack {
    mbid: Option<String>,
    duration: u64,
    aliases: Vec<KoitoAlias>,
}

#[derive(Serialize)]
struct KoitoAlbum {
    image_url: String,
    mbid: Option<String>,
    aliases: Vec<KoitoAlias>,
    various_artists: bool,
}

#[derive(Serialize)]
struct KoitoArtist {
    image_url: String,
    mbid: Option<String>,
    is_primary: bool,
    aliases: Vec<KoitoAlias>,
}

#[derive(Serialize)]
struct KoitoAlias {
    alias: String,
    source: String,
    is_primary: bool,
}

fn alias(name: &str) -> KoitoAlias {
    KoitoAlias {
        alias: name.to_string(),
        source: "Canonical".to_string(),
        is_primary: true,
    }
}

fn koito_listens(items: &[ExportItem]) -> Result<Vec<KoitoListen>> {
    items
        .iter()
        .map(|item| {
            let listen = &item.listen;
            let listened_at = Timestamp::from_second(listen.timestamp_utc)
                .context("Invalid scrobble timestamp for Koito export")?
                .to_string();
            let album = listen.album.as_deref().unwrap_or("Unknown Album");
            Ok(KoitoListen {
                listened_at,
                client: USER_AGENT.to_string(),
                track: KoitoTrack {
                    mbid: listen.track_mbid.clone(),
                    duration: 0,
                    aliases: vec![alias(&listen.title)],
                },
                album: KoitoAlbum {
                    image_url: String::new(),
                    mbid: listen.album_mbid.clone(),
                    aliases: vec![alias(album)],
                    various_artists: false,
                },
                artists: vec![KoitoArtist {
                    image_url: String::new(),
                    mbid: listen.artist_mbid.clone(),
                    is_primary: true,
                    aliases: vec![alias(&listen.artist)],
                }],
            })
        })
        .collect()
}

/// Writes Koito v1 import JSON files for drop-in use in Koito's `import/` directory.
pub struct KoitoFileDestination {
    output_dir: PathBuf,
    state: Mutex<Option<KoitoFileState>>,
}

struct KoitoFileState {
    context: DestinationRunContext,
    sequence: u64,
}

impl KoitoFileDestination {
    pub fn new(output_dir: impl Into<PathBuf>) -> Self {
        Self {
            output_dir: output_dir.into(),
            state: Mutex::new(None),
        }
    }

    pub fn output_dir(&self) -> &PathBuf {
        &self.output_dir
    }
}

#[async_trait(?Send)]
impl Destination for KoitoFileDestination {
    fn descriptor(&self) -> DestinationDescriptor {
        DestinationDescriptor {
            id: "koito-file".to_string(),
            display_name: "Koito import file".to_string(),
            account_key: format!(
                "koito-file:{}",
                std::path::absolute(&self.output_dir)
                    .unwrap_or_else(|_| self.output_dir.clone())
                    .display()
            ),
            batch_size: 500,
            public: false,
        }
    }

    async fn begin(&self, context: &DestinationRunContext) -> Result<()> {
        let mut state = self
            .state
            .lock()
            .map_err(|_| anyhow::anyhow!("Koito state lock poisoned"))?;
        *state = Some(KoitoFileState {
            context: context.clone(),
            sequence: 0,
        });
        Ok(())
    }

    async fn write_batch(&self, items: &[ExportItem]) -> Result<BatchReceipt, DestinationError> {
        let mut guard = self
            .state
            .lock()
            .map_err(|_| DestinationError::new("state", "Koito state lock poisoned", false))?;
        let state = guard.as_mut().ok_or_else(|| {
            DestinationError::new("state", "Koito destination was not started", false)
        })?;
        if state.context.dry_run {
            return Ok(BatchReceipt {
                accepted: items.iter().map(|item| item.source_id).collect(),
                remote_keys: HashMap::new(),
                failures: Vec::new(),
            });
        }
        state.sequence += 1;
        let exported_at = Timestamp::from_second(state.context.started_at)
            .map_err(|err| DestinationError::new("timestamp", err.to_string(), false))?
            .to_string();
        let export = KoitoExport {
            version: "1".to_string(),
            exported_at,
            user: state.context.account_name.clone(),
            listens: koito_listens(items)
                .map_err(|err| DestinationError::new("mapping", err.to_string(), false))?,
        };
        let unique = NEXT_FILE.fetch_add(1, Ordering::Relaxed);
        let path = self.output_dir.join(format!(
            "koito_export_{}_{}_{}_{}.json",
            state.context.run_id,
            state.sequence,
            std::process::id(),
            unique
        ));
        write_atomic(&path, |file| {
            serde_json::to_writer_pretty(file, &export).context("Error writing Koito export")
        })
        .map_err(|err| DestinationError::new("write", err.to_string(), false))?;
        Ok(BatchReceipt {
            accepted: items.iter().map(|item| item.source_id).collect(),
            remote_keys: items
                .iter()
                .map(|item| (item.source_id, path.display().to_string()))
                .collect::<HashMap<_, _>>(),
            failures: Vec::new(),
        })
    }

    async fn finish(&self, _context: &DestinationRunContext, _status: ExportStatus) -> Result<()> {
        if let Ok(mut state) = self.state.lock() {
            *state = None;
        }
        Ok(())
    }
}

#[derive(Serialize)]
struct LbzRequest {
    listen_type: &'static str,
    payload: Vec<LbzPayload>,
}

#[derive(Serialize)]
struct LbzPayload {
    listened_at: i64,
    track_metadata: LbzTrackMetadata,
}

#[derive(Serialize)]
struct LbzTrackMetadata {
    artist_name: String,
    track_name: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    release_name: Option<String>,
    mbid_mapping: LbzMbidMapping,
    additional_info: LbzAdditionalInfo,
}

#[derive(Serialize, Default)]
struct LbzMbidMapping {
    #[serde(skip_serializing_if = "Option::is_none")]
    release_mbid: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    recording_mbid: Option<String>,
    artist_mbids: Vec<String>,
}

#[derive(Serialize)]
struct LbzAdditionalInfo {
    submission_client: String,
    submission_client_version: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    release_mbid: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    recording_mbid: Option<String>,
    artist_mbids: Vec<String>,
}

fn lbz_request(items: &[ExportItem]) -> LbzRequest {
    LbzRequest {
        listen_type: "import",
        payload: items
            .iter()
            .map(|item| {
                let listen = &item.listen;
                let artist_mbids = listen.artist_mbid.clone().into_iter().collect::<Vec<_>>();
                LbzPayload {
                    listened_at: listen.timestamp_utc,
                    track_metadata: LbzTrackMetadata {
                        artist_name: listen.artist.clone(),
                        track_name: listen.title.clone(),
                        release_name: listen.album.clone(),
                        mbid_mapping: LbzMbidMapping {
                            release_mbid: listen.album_mbid.clone(),
                            recording_mbid: listen.track_mbid.clone(),
                            artist_mbids: artist_mbids.clone(),
                        },
                        additional_info: LbzAdditionalInfo {
                            submission_client: "rustfm-scraper".to_string(),
                            submission_client_version: env!("CARGO_PKG_VERSION").to_string(),
                            release_mbid: listen.album_mbid.clone(),
                            recording_mbid: listen.track_mbid.clone(),
                            artist_mbids,
                        },
                    },
                }
            })
            .collect(),
    }
}

/// Sends listens directly to Koito's ListenBrainz-compatible import endpoint.
pub struct KoitoApiDestination {
    base_url: Url,
    api_key: String,
    client: reqwest::Client,
}

impl KoitoApiDestination {
    pub fn new(base_url: &str, api_key: impl Into<String>) -> Result<Self> {
        let base_url = Url::parse(base_url).context("Invalid Koito base URL")?;
        if !matches!(base_url.scheme(), "http" | "https") {
            bail!("Koito base URL must use http or https");
        }
        if !base_url.username().is_empty()
            || base_url.password().is_some()
            || base_url.query().is_some()
            || base_url.fragment().is_some()
        {
            bail!("Koito base URL must not contain userinfo, query parameters, or fragments");
        }
        let client = reqwest::Client::builder()
            .timeout(Duration::from_secs(30))
            .user_agent(USER_AGENT)
            .build()
            .context("Error building Koito HTTP client")?;
        Ok(Self {
            base_url,
            api_key: api_key.into(),
            client,
        })
    }

    fn account_key(&self) -> String {
        self.base_url.origin().ascii_serialization()
    }

    fn redact(&self, message: &str) -> String {
        if self.api_key.is_empty() {
            message.to_string()
        } else {
            message.replace(&self.api_key, "[REDACTED]")
        }
    }

    async fn post_batch(&self, request: &LbzRequest) -> Result<(), DestinationError> {
        let mut base = self.base_url.clone();
        if !base.path().ends_with('/') {
            base.set_path(&format!("{}/", base.path()));
        }
        let url = base
            .join("apis/listenbrainz/1/submit-listens")
            .map_err(|err| DestinationError::new("url", self.redact(&err.to_string()), false))?;
        let mut last_error = None;
        for attempt in 0..KOITO_MAX_ATTEMPTS {
            let response = self
                .client
                .post(url.clone())
                .header("Authorization", format!("Token {}", self.api_key))
                .json(request)
                .send()
                .await
                .map_err(|err| {
                    DestinationError::new("transport", self.redact(&err.to_string()), true)
                });
            let response = match response {
                Ok(response) => response,
                Err(err) if attempt + 1 < KOITO_MAX_ATTEMPTS => {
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
            let message = self.redact(&format!("Koito returned HTTP {status}: {body}"));
            let error = DestinationError::new(
                format!("http_{}", status.as_u16()),
                message,
                status.as_u16() == 429 || status.is_server_error(),
            );
            if error.retryable && attempt + 1 < KOITO_MAX_ATTEMPTS {
                last_error = Some(error);
                let delay = retry_after
                    .unwrap_or_else(|| Duration::from_millis(100 * (attempt as u64 + 1)));
                tokio::time::sleep(delay).await;
                continue;
            }
            return Err(error);
        }
        Err(last_error
            .unwrap_or_else(|| DestinationError::new("transport", "Koito request failed", true)))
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
impl Destination for KoitoApiDestination {
    fn descriptor(&self) -> DestinationDescriptor {
        DestinationDescriptor {
            id: "koito-api".to_string(),
            display_name: "Koito (ListenBrainz API)".to_string(),
            account_key: self.account_key(),
            batch_size: 1000,
            public: false,
        }
    }

    async fn begin(&self, context: &DestinationRunContext) -> Result<()> {
        if !context.dry_run && self.api_key.trim().is_empty() {
            bail!("Koito API key is required");
        }
        Ok(())
    }

    async fn write_batch(&self, items: &[ExportItem]) -> Result<BatchReceipt, DestinationError> {
        if items.is_empty() {
            return Ok(BatchReceipt::default());
        }
        self.post_batch(&lbz_request(items)).await?;
        Ok(BatchReceipt {
            accepted: items.iter().map(|item| item.source_id).collect(),
            remote_keys: HashMap::new(),
            failures: Vec::new(),
        })
    }

    async fn finish(&self, _context: &DestinationRunContext, _status: ExportStatus) -> Result<()> {
        Ok(())
    }
}
