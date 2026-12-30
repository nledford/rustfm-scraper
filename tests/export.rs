use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use rustfm_scraper::application::export::{ExportHistory, ExportRequest};
use rustfm_scraper::application::ports::{Clock, ExportHistorySource, ExportLedger, ScrobbleStore};
use rustfm_scraper::cli::presentation::ConsoleReporter;
use rustfm_scraper::domain::{History, Scrobble, ScrobbleSeed, UserProfile};
use rustfm_scraper::infrastructure::destinations::{
    KoitoApiDestination, KoitoFileDestination, TealDestination,
};
use rustfm_scraper::infrastructure::storage::SqliteStore;

static NEXT_DIR: AtomicUsize = AtomicUsize::new(0);
const FETCHED_AT: i64 = 1_700_000_000;

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "rfm-export-{}-{}",
            std::process::id(),
            NEXT_DIR.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&path).unwrap();
        Self { path }
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.path);
    }
}

struct FixedClock(i64);

impl Clock for FixedClock {
    fn now_unix(&self) -> i64 {
        self.0
    }

    fn today_start_unix(&self) -> i64 {
        self.0 - self.0.rem_euclid(86_400)
    }
}

fn scrobble(timestamp_utc: i64, title: &str, album: Option<&str>, mbid: Option<&str>) -> Scrobble {
    Scrobble::new(ScrobbleSeed {
        title: title.into(),
        artist: "Artist".into(),
        album: album.map(str::to_string),
        track_mbid: mbid.map(str::to_string),
        artist_mbid: Some("11111111-1111-1111-1111-111111111111".into()),
        album_mbid: Some("22222222-2222-2222-2222-222222222222".into()),
        track_url: Some("https://www.last.fm/music/Artist/_/Track".into()),
        artist_url: None,
        album_url: None,
        loved: None,
        loved_observed_at: None,
        timestamp_utc,
        source: "lastfm".into(),
        fetched_at_utc: FETCHED_AT,
    })
    .unwrap()
}

fn scrobble_with_mbids(
    timestamp_utc: i64,
    title: &str,
    artist_mbid: Option<&str>,
    track_mbid: Option<&str>,
    fetched_at: i64,
) -> Scrobble {
    Scrobble::new(ScrobbleSeed {
        title: title.into(),
        artist: "Artist".into(),
        album: Some("Album".into()),
        track_mbid: track_mbid.map(str::to_string),
        artist_mbid: artist_mbid.map(str::to_string),
        album_mbid: None,
        track_url: None,
        artist_url: None,
        album_url: None,
        loved: None,
        loved_observed_at: None,
        timestamp_utc,
        source: "lastfm".into(),
        fetched_at_utc: fetched_at,
    })
    .unwrap()
}

async fn seed(store: &SqliteStore, scrobbles: Vec<Scrobble>) {
    ScrobbleStore::ensure_ready(store).await.unwrap();
    store
        .reconcile_profile(
            &UserProfile {
                lastfm_id: Some("user-1".into()),
                name: "tester".into(),
                play_count: scrobbles.len() as i32,
                profile_url: None,
                registered_at: None,
            },
            FETCHED_AT,
        )
        .await
        .unwrap();
    store.save(&History::new(scrobbles), None).await.unwrap();
}

fn koito_files(dir: &Path) -> Vec<PathBuf> {
    if !dir.exists() {
        return Vec::new();
    }
    let mut files = fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.contains("koito"))
        })
        .collect::<Vec<_>>();
    files.sort();
    files
}

#[tokio::test]
async fn koito_file_export_writes_golden_payload_and_resumes() {
    let dir = TempDir::new();
    let store = SqliteStore::new(&dir.path);
    seed(
        &store,
        vec![
            scrobble(100, "First", Some("Album"), None),
            scrobble(
                200,
                "Second",
                None,
                Some("33333333-3333-3333-3333-333333333333"),
            ),
        ],
    )
    .await;
    let output_dir = dir.path.join("koito-out");
    let destination = KoitoFileDestination::new(&output_dir);
    let clock = FixedClock(1_700_000_100);
    let source: &dyn ExportHistorySource = &store;
    let ledger: &dyn ExportLedger = &store;
    let mut reporter = ConsoleReporter::new(Vec::new());

    let first = ExportHistory::new(source, ledger, &destination, &clock)
        .execute(ExportRequest::default(), &mut reporter)
        .await
        .unwrap();
    assert_eq!(first.sent, 2);
    assert_eq!(first.failed, 0);
    let files = koito_files(&output_dir);
    assert_eq!(files.len(), 1);
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(
            fs::metadata(&files[0]).unwrap().permissions().mode() & 0o777,
            0o600
        );
        assert_eq!(
            fs::metadata(&output_dir).unwrap().permissions().mode() & 0o777,
            0o700
        );
    }
    let payload: serde_json::Value = serde_json::from_slice(&fs::read(&files[0]).unwrap()).unwrap();
    eprintln!(
        "KOITO_PAYLOAD_BEGIN\n{}\nKOITO_PAYLOAD_END",
        serde_json::to_string_pretty(&payload).unwrap()
    );
    assert_eq!(payload["version"], "1");
    assert_eq!(payload["user"], "tester");
    assert_eq!(payload["listens"].as_array().unwrap().len(), 2);
    assert_eq!(
        payload["listens"][0]["track"]["aliases"][0]["alias"],
        "First"
    );
    assert_eq!(
        payload["listens"][1]["album"]["aliases"][0]["alias"],
        "Unknown Album"
    );
    assert_eq!(
        payload["listens"][1]["track"]["mbid"],
        "33333333-3333-3333-3333-333333333333"
    );
    assert_eq!(
        payload["listens"][0]["artists"][0]["mbid"],
        "11111111-1111-1111-1111-111111111111"
    );

    let second = ExportHistory::new(source, ledger, &destination, &clock)
        .execute(ExportRequest::default(), &mut reporter)
        .await
        .unwrap();
    assert_eq!(second.sent, 0);
    assert_eq!(second.skipped, 2);
    assert_eq!(koito_files(&output_dir).len(), 1);
}

#[tokio::test]
async fn koito_file_dry_run_and_fresh_semantics() {
    let dir = TempDir::new();
    let store = SqliteStore::new(&dir.path);
    seed(&store, vec![scrobble(100, "First", Some("Album"), None)]).await;
    let output_dir = dir.path.join("koito-out");
    let destination = KoitoFileDestination::new(&output_dir);
    let clock = FixedClock(FETCHED_AT);
    let source: &dyn ExportHistorySource = &store;
    let ledger: &dyn ExportLedger = &store;
    let mut reporter = ConsoleReporter::new(Vec::new());

    let dry = ExportHistory::new(source, ledger, &destination, &clock)
        .execute(
            ExportRequest {
                dry_run: true,
                ..Default::default()
            },
            &mut reporter,
        )
        .await
        .unwrap();
    assert_eq!(dry.planned, 1);
    assert_eq!(dry.sent, 0);
    assert!(koito_files(&output_dir).is_empty());
    let pool = store.pool().await.unwrap();
    for query in [
        "SELECT COUNT(*) FROM export_runs",
        "SELECT COUNT(*) FROM export_items",
    ] {
        let count: i64 = sqlx::query_scalar(query).fetch_one(&pool).await.unwrap();
        assert_eq!(count, 0, "dry run mutated {query}");
    }

    ExportHistory::new(source, ledger, &destination, &clock)
        .execute(ExportRequest::default(), &mut reporter)
        .await
        .unwrap();
    let dry_fresh = ExportHistory::new(source, ledger, &destination, &clock)
        .execute(
            ExportRequest {
                dry_run: true,
                fresh: true,
                ..Default::default()
            },
            &mut reporter,
        )
        .await
        .unwrap();
    assert_eq!(dry_fresh.planned, 1);
    let still_sent: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM export_items WHERE status = 'sent'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(still_sent, 1, "dry-run fresh mutated sent ledger state");
    let normal = ExportHistory::new(source, ledger, &destination, &clock)
        .execute(ExportRequest::default(), &mut reporter)
        .await
        .unwrap();
    assert_eq!(normal.sent, 0);
    assert_eq!(normal.skipped, 1);
    let fresh = ExportHistory::new(source, ledger, &destination, &clock)
        .execute(
            ExportRequest {
                fresh: true,
                ..Default::default()
            },
            &mut reporter,
        )
        .await
        .unwrap();
    assert_eq!(fresh.sent, 1);
    assert_eq!(koito_files(&output_dir).len(), 2);
}

async fn read_http_request(stream: &mut tokio::net::TcpStream) -> String {
    use tokio::io::AsyncReadExt;

    let mut request = Vec::new();
    let mut buffer = [0_u8; 4096];
    let header_end = loop {
        let read = tokio::time::timeout(Duration::from_secs(5), stream.read(&mut buffer))
            .await
            .expect("timed out reading mock HTTP request")
            .unwrap();
        if read == 0 {
            break request
                .windows(4)
                .position(|window| window == b"\r\n\r\n")
                .unwrap_or(request.len());
        }
        request.extend_from_slice(&buffer[..read]);
        if let Some(header_end) = request.windows(4).position(|window| window == b"\r\n\r\n") {
            break header_end;
        }
    };
    let headers = String::from_utf8_lossy(&request[..header_end]);
    let content_length = headers
        .lines()
        .filter_map(|line| line.split_once(':'))
        .find_map(|(name, value)| {
            name.eq_ignore_ascii_case("content-length")
                .then(|| value.trim().parse::<usize>().ok())
                .flatten()
        })
        .unwrap_or(0);
    while request.len() < header_end + 4 + content_length {
        let read = tokio::time::timeout(Duration::from_secs(5), stream.read(&mut buffer))
            .await
            .expect("timed out reading mock HTTP body")
            .unwrap();
        if read == 0 {
            break;
        }
        request.extend_from_slice(&buffer[..read]);
    }
    String::from_utf8_lossy(&request).to_string()
}

#[tokio::test]
async fn koito_api_destination_sends_import_payload_with_token() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.unwrap();
        let request = read_http_request(&mut stream).await;
        use tokio::io::AsyncWriteExt;
        stream
            .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n{}")
            .await
            .unwrap();
        request
    });

    let dir = TempDir::new();
    let store = SqliteStore::new(&dir.path);
    seed(
        &store,
        vec![scrobble(
            100,
            "First",
            Some("Album"),
            Some("33333333-3333-3333-3333-333333333333"),
        )],
    )
    .await;
    let destination = KoitoApiDestination::new(&format!("http://{addr}"), "secret-key").unwrap();
    let clock = FixedClock(FETCHED_AT);
    let source: &dyn ExportHistorySource = &store;
    let ledger: &dyn ExportLedger = &store;
    let mut reporter = ConsoleReporter::new(Vec::new());
    let outcome = ExportHistory::new(source, ledger, &destination, &clock)
        .execute(ExportRequest::default(), &mut reporter)
        .await
        .unwrap();
    assert_eq!(outcome.sent, 1);
    let request = server.await.unwrap();
    assert!(request.starts_with("POST /apis/listenbrainz/1/submit-listens"));
    assert!(
        request
            .to_ascii_lowercase()
            .contains("authorization: token secret-key")
    );
    assert!(request.contains("\"listen_type\":\"import\""));
    assert!(request.contains("\"artist_name\":\"Artist\""));
    assert!(request.contains("\"recording_mbid\":\"33333333-3333-3333-3333-333333333333\""));
    let body = request
        .split_once("\r\n\r\n")
        .map(|(_, body)| body)
        .unwrap_or_default();
    let payload: serde_json::Value = serde_json::from_str(body).unwrap();
    assert_eq!(payload["listen_type"], "import");
    assert_eq!(
        payload["payload"][0]["track_metadata"]["artist_name"],
        "Artist"
    );
}

#[tokio::test]
async fn teal_destination_writes_fm_teal_feed_play_records() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let mut requests = Vec::new();
        for _ in 0..2 {
            let (mut stream, _) = listener.accept().await.unwrap();
            requests.push(read_http_request(&mut stream).await);
            use tokio::io::AsyncWriteExt;
            stream
                .write_all(b"HTTP/1.1 200 OK\r\nContent-Length: 2\r\n\r\n{}")
                .await
                .unwrap();
        }
        requests
    });

    let dir = TempDir::new();
    let store = SqliteStore::new(&dir.path);
    seed(
        &store,
        vec![
            scrobble(
                100,
                "First",
                Some("Album"),
                Some("33333333-3333-3333-3333-333333333333"),
            ),
            scrobble(
                100,
                "Second",
                Some("Album"),
                Some("44444444-4444-4444-4444-444444444444"),
            ),
        ],
    )
    .await;
    let destination =
        TealDestination::new(&format!("http://{addr}"), "did:plc:test", "teal-token").unwrap();
    let clock = FixedClock(FETCHED_AT);
    let source: &dyn ExportHistorySource = &store;
    let ledger: &dyn ExportLedger = &store;
    let mut reporter = ConsoleReporter::new(Vec::new());
    let outcome = ExportHistory::new(source, ledger, &destination, &clock)
        .execute(ExportRequest::default(), &mut reporter)
        .await
        .unwrap();
    assert_eq!(outcome.sent, 2);
    let requests = server.await.unwrap();
    assert_eq!(requests.len(), 2);
    let mut rkeys = Vec::new();
    for request in &requests {
        assert!(request.starts_with("POST /xrpc/com.atproto.repo.putRecord"));
        assert!(
            request
                .to_ascii_lowercase()
                .contains("authorization: bearer teal-token")
        );
        assert!(request.contains("\"repo\":\"did:plc:test\""));
        assert!(request.contains("\"collection\":\"fm.teal.feed.play\""));
        let rkey = request
            .split("\"rkey\":\"")
            .nth(1)
            .unwrap()
            .split('"')
            .next()
            .unwrap()
            .to_string();
        assert_eq!(rkey.len(), 13);
        assert!("234567abcdefghij".contains(rkey.chars().next().unwrap()));
        assert!(
            rkey.chars()
                .all(|c| "234567abcdefghijklmnopqrstuvwxyz".contains(c))
        );
        rkeys.push(rkey);
    }
    assert_ne!(rkeys[0], rkeys[1]);
    let first_body = requests[0]
        .split_once("\r\n\r\n")
        .map(|(_, body)| body)
        .unwrap_or_default();
    let first_json: serde_json::Value = serde_json::from_str(first_body).unwrap();
    eprintln!(
        "TEAL_PAYLOAD_BEGIN\n{}\nTEAL_PAYLOAD_END",
        serde_json::to_string_pretty(&first_json).unwrap()
    );
    let combined = requests.join("\n");
    assert!(combined.contains("\"trackName\":\"First\""));
    assert!(combined.contains("\"trackName\":\"Second\""));
    assert!(combined.contains("\"recordingMbId\":\"mbid:33333333-3333-3333-3333-333333333333\""));
    assert!(combined.contains("\"releaseMbId\":\"mbid:22222222-2222-2222-2222-222222222222\""));
    assert!(combined.contains("\"artistMbId\":\"mbid:11111111-1111-1111-1111-111111111111\""));
}

#[tokio::test]
async fn export_source_pages_in_stable_order_and_filters_window() {
    let dir = TempDir::new();
    let store = SqliteStore::new(&dir.path);
    seed(
        &store,
        vec![
            scrobble(300, "Third", Some("Album"), None),
            scrobble(100, "First", Some("Album"), None),
            scrobble(200, "Second", Some("Album"), None),
        ],
    )
    .await;
    let source: &dyn ExportHistorySource = &store;
    let filter = rustfm_scraper::application::export::ExportFilter {
        from: Some(150),
        to: Some(300),
    };
    let first = source.page(None, &filter, 1).await.unwrap();
    assert_eq!(first.items.len(), 1);
    assert_eq!(first.items[0].listen.title, "Second");
    assert!(first.next_cursor.is_some());
    let second = source
        .page(first.next_cursor.as_ref(), &filter, 10)
        .await
        .unwrap();
    assert_eq!(second.items.len(), 1);
    assert_eq!(second.items[0].listen.title, "Third");
    assert!(second.next_cursor.is_none());
}

#[tokio::test]
async fn export_ledger_records_run_and_item_states() {
    use rustfm_scraper::application::ports::{
        ExportLedger, ExportRunFinish, ExportRunStart, ExportStatus,
    };

    let dir = TempDir::new();
    let store = SqliteStore::new(&dir.path);
    seed(&store, vec![scrobble(100, "First", Some("Album"), None)]).await;
    let ledger: &dyn ExportLedger = &store;
    let run_id = ledger
        .begin_run(&ExportRunStart {
            destination: "test".into(),
            destination_account: "account".into(),
            mode: "full".into(),
            from: None,
            to: None,
            started_at: 10,
            app_version: Some("test".into()),
        })
        .await
        .unwrap();
    ledger
        .record_sent(run_id, "test", "account", 1, None, 11)
        .await
        .unwrap();
    assert!(
        ledger
            .completed_source_ids("test", "account")
            .await
            .unwrap()
            .contains(&1)
    );
    ledger
        .finish_run(
            run_id,
            &ExportRunFinish {
                status: ExportStatus::Succeeded,
                finished_at: 12,
                items_seen: 1,
                items_sent: 1,
                items_skipped: 0,
                items_failed: 0,
                error_code: None,
            },
        )
        .await
        .unwrap();
    let pool = store.pool().await.unwrap();
    let (status, sent): (String, i64) =
        sqlx::query_as("SELECT status, items_sent FROM export_runs WHERE id = ?1")
            .bind(run_id)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(status, "succeeded");
    assert_eq!(sent, 1);
}

#[tokio::test]
async fn koito_api_errors_redact_api_key() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let (mut stream, _) = listener.accept().await.unwrap();
        let _ = read_http_request(&mut stream).await;
        use tokio::io::AsyncWriteExt;
        let body = "bad token secret-key";
        let response = format!(
            "HTTP/1.1 401 Unauthorized\r\nContent-Length: {}\r\n\r\n{}",
            body.len(),
            body
        );
        stream.write_all(response.as_bytes()).await.unwrap();
    });

    let dir = TempDir::new();
    let store = SqliteStore::new(&dir.path);
    seed(&store, vec![scrobble(100, "First", Some("Album"), None)]).await;
    let destination = KoitoApiDestination::new(&format!("http://{addr}"), "secret-key").unwrap();
    let clock = FixedClock(FETCHED_AT);
    let source: &dyn ExportHistorySource = &store;
    let ledger: &dyn ExportLedger = &store;
    let mut reporter = ConsoleReporter::new(Vec::new());
    let error = ExportHistory::new(source, ledger, &destination, &clock)
        .execute(ExportRequest::default(), &mut reporter)
        .await
        .unwrap_err();
    let message = error.to_string();
    assert!(
        !message.contains("secret-key"),
        "secret leaked in error: {message}"
    );
    assert!(
        message.contains("[REDACTED]"),
        "expected redaction marker: {message}"
    );
    server.await.unwrap();
}

#[tokio::test]
async fn catalog_merge_preserves_sent_export_ledger_state() {
    use rustfm_scraper::application::ports::{ExportLedger, ExportRunStart};

    let dir = TempDir::new();
    let store = SqliteStore::new(&dir.path);
    ScrobbleStore::ensure_ready(&store).await.unwrap();
    let artist_mbid = "11111111-1111-1111-1111-111111111111";
    let track_mbid = "22222222-2222-2222-2222-222222222222";

    store
        .append(
            &[scrobble_with_mbids(
                100,
                "Track",
                Some(artist_mbid),
                None,
                10,
            )],
            None,
        )
        .await
        .unwrap();
    store
        .append(&[scrobble_with_mbids(100, "Track", None, None, 20)], None)
        .await
        .unwrap();

    let ledger: &dyn ExportLedger = &store;
    let run_id = ledger
        .begin_run(&ExportRunStart {
            destination: "test".into(),
            destination_account: "account".into(),
            mode: "full".into(),
            from: None,
            to: None,
            started_at: 1,
            app_version: None,
        })
        .await
        .unwrap();
    let ids: Vec<i64> = sqlx::query_scalar("SELECT id FROM scrobbles ORDER BY id")
        .fetch_all(&store.pool().await.unwrap())
        .await
        .unwrap();
    assert_eq!(ids.len(), 2);
    for id in ids {
        ledger
            .record_sent(run_id, "test", "account", id, None, 2)
            .await
            .unwrap();
    }

    store
        .append(
            &[scrobble_with_mbids(
                300,
                "Track",
                Some(artist_mbid),
                Some(track_mbid),
                30,
            )],
            None,
        )
        .await
        .unwrap();

    let pool = store.pool().await.unwrap();
    let surviving: (i64,) = sqlx::query_as("SELECT id FROM scrobbles WHERE scrobbled_at = 100")
        .fetch_one(&pool)
        .await
        .unwrap();
    let completed = ledger
        .completed_source_ids("test", "account")
        .await
        .unwrap();
    assert!(
        completed.contains(&surviving.0),
        "surviving scrobble {} lost its sent export state; completed={completed:?}",
        surviving.0
    );
}

#[test]
fn destination_constructors_reject_unsafe_urls() {
    for url in [
        "ftp://example.invalid",
        "https://user:pass@example.invalid",
        "https://example.invalid/?token=secret",
        "https://example.invalid/#fragment",
    ] {
        assert!(
            KoitoApiDestination::new(url, "key").is_err(),
            "Koito accepted {url}"
        );
        assert!(
            TealDestination::new(url, "did:plc:test", "token").is_err(),
            "teal accepted {url}"
        );
    }
}

#[tokio::test]
async fn koito_file_ledger_is_portable_across_output_dirs() {
    use rustfm_scraper::application::ports::Destination;

    let dir = TempDir::new();
    let store = SqliteStore::new(&dir.path);
    seed(
        &store,
        vec![
            scrobble(100, "First", Some("Album"), None),
            scrobble(200, "Second", Some("Album"), None),
        ],
    )
    .await;

    let output_dir_a = dir.path.join("backup-a").join("exports").join("koito");
    let output_dir_b = dir.path.join("backup-b").join("exports").join("koito");
    let dest_a = KoitoFileDestination::new(&output_dir_a);
    let dest_b = KoitoFileDestination::new(&output_dir_b);

    assert_eq!(
        dest_a.descriptor().account_key,
        dest_b.descriptor().account_key,
        "Koito file ledger account_key must not depend on output directory path"
    );

    let clock = FixedClock(FETCHED_AT);
    let source: &dyn ExportHistorySource = &store;
    let ledger: &dyn ExportLedger = &store;
    let mut reporter = ConsoleReporter::new(Vec::new());

    let first = ExportHistory::new(source, ledger, &dest_a, &clock)
        .execute(ExportRequest::default(), &mut reporter)
        .await
        .unwrap();
    assert_eq!(first.sent, 2);
    assert_eq!(koito_files(&output_dir_a).len(), 1);

    let second = ExportHistory::new(source, ledger, &dest_b, &clock)
        .execute(ExportRequest::default(), &mut reporter)
        .await
        .unwrap();
    assert_eq!(second.sent, 0);
    assert_eq!(second.skipped, 2);
    assert!(koito_files(&output_dir_b).is_empty());
}
