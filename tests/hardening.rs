use std::fs;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use rustfm_scraper::application::ports::ScrobbleStore;
use rustfm_scraper::domain::{History, Scrobble, ScrobbleSeed};
use rustfm_scraper::infrastructure::storage::{CsvStore, JsonStore, SqliteStore};

static NEXT_DIR: AtomicUsize = AtomicUsize::new(0);

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "rfm-hardening-{}-{}",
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

fn scrobble(timestamp_utc: i64, title: &str) -> Scrobble {
    Scrobble::new(ScrobbleSeed {
        title: title.into(),
        artist: "Artist".into(),
        album: Some("Album".into()),
        track_mbid: None,
        artist_mbid: None,
        album_mbid: None,
        track_url: None,
        artist_url: None,
        album_url: None,
        loved: Some(false),
        loved_observed_at: Some(timestamp_utc.max(1)),
        timestamp_utc,
        source: "lastfm".into(),
        fetched_at_utc: timestamp_utc.max(1),
    })
    .unwrap()
}

#[tokio::test]
async fn sqlite_enforces_foreign_keys_checks_and_partial_indexes() {
    let dir = TempDir::new();
    let store = SqliteStore::new(&dir.path);
    store.ensure_ready().await.unwrap();
    let pool = store.pool().await.unwrap();

    let foreign_key_error = sqlx::query(
        "INSERT INTO scrobbles (track_id, scrobbled_at, source, fetched_at) VALUES (999, 1, 'lastfm', 1)",
    )
    .execute(&pool)
    .await;
    assert!(foreign_key_error.is_err());

    let profile_check =
        sqlx::query("INSERT INTO profile (id, username, updated_at) VALUES (2, 'tester', 1)")
            .execute(&pool)
            .await;
    assert!(profile_check.is_err());

    let mbid_check =
        sqlx::query("INSERT INTO artists (mbid, name, name_key, first_seen_at, updated_at) VALUES ('BAD', 'A', 'a', 1, 1)")
            .execute(&pool)
            .await;
    assert!(mbid_check.is_err());

    let bad_source = sqlx::query(
        "INSERT INTO fetch_runs (source, started_at, finished_at, status, tracks_seen, tracks_added) VALUES ('spotify', 1, 2, 'succeeded', 0, 0)",
    )
    .execute(&pool)
    .await;
    assert!(bad_source.is_err());
    let invalid_counts = sqlx::query(
        "INSERT INTO fetch_runs (source, started_at, finished_at, status, tracks_seen, tracks_added) VALUES ('lastfm', 1, 2, 'succeeded', 1, 2)",
    )
    .execute(&pool)
    .await;
    assert!(invalid_counts.is_err());

    sqlx::query(
        "INSERT INTO artists (name, name_key, first_seen_at, updated_at) VALUES ('A', 'a', 1, 1)",
    )
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO albums (artist_id, title, title_key, first_seen_at, updated_at) VALUES (1, 'Album', 'album', 1, 1)",
    )
    .execute(&pool)
    .await
    .unwrap();
    let duplicate_album = sqlx::query(
        "INSERT INTO albums (artist_id, title, title_key, first_seen_at, updated_at) VALUES (1, 'Album', 'album', 1, 1)",
    )
    .execute(&pool)
    .await;
    assert!(duplicate_album.is_err());
    pool.close().await;
}

#[tokio::test]
async fn concurrent_append_keeps_all_events_and_close_reopens_cleanly() {
    let dir = TempDir::new();
    let store = SqliteStore::new(&dir.path);
    store.ensure_ready().await.unwrap();

    let left_scrobble = scrobble(100, "Left");
    let right_scrobble = scrobble(200, "Right");
    let (left, right) = tokio::join!(
        store.append(std::slice::from_ref(&left_scrobble), None),
        store.append(std::slice::from_ref(&right_scrobble), None)
    );
    assert!(left.is_ok());
    assert!(right.is_ok());
    let loaded = store.load().await.unwrap().unwrap();
    assert_eq!(loaded.len(), 2);

    store.close().await.unwrap();
    let loaded_after_close = store.load().await.unwrap().unwrap();
    assert_eq!(loaded_after_close.len(), 2);
    store.close().await.unwrap();
}

#[cfg(unix)]
#[tokio::test]
async fn data_directory_and_files_are_private() {
    use std::os::unix::fs::PermissionsExt;

    let dir = TempDir::new();
    let data_dir = dir.path.join("data");
    let store = SqliteStore::new(&data_dir);
    store.ensure_ready().await.unwrap();
    assert_eq!(
        fs::metadata(&data_dir).unwrap().permissions().mode() & 0o777,
        0o700
    );
    assert_eq!(
        fs::metadata(store.path()).unwrap().permissions().mode() & 0o777,
        0o600
    );

    let csv = CsvStore::new(&data_dir);
    csv.save(&History::new(vec![scrobble(100, "Track")]), None)
        .await
        .unwrap();
    assert_eq!(
        fs::metadata(csv.path()).unwrap().permissions().mode() & 0o777,
        0o600
    );
    let json = JsonStore::new(&data_dir);
    json.save(&History::new(vec![scrobble(100, "Track")]), None)
        .await
        .unwrap();
    assert_eq!(
        fs::metadata(json.path()).unwrap().permissions().mode() & 0o777,
        0o600
    );
    let notice = data_dir.join("rustfm-scraper.NOTICE.txt");
    assert!(notice.exists());
    let notice_text = fs::read_to_string(notice).unwrap();
    assert!(notice_text.contains("Last.fm"));
    assert!(notice_text.contains("https://www.last.fm/api/tos"));
}

#[tokio::test]
async fn export_readers_reject_bad_headers_versions_and_sources() {
    let dir = TempDir::new();
    let csv = CsvStore::new(&dir.path);
    fs::write(csv.path(), "wrong,header\n1,2\n").unwrap();
    assert!(csv.load().await.is_err());

    fs::write(
        csv.path(),
        "schema_version,timestamp_utc,title,artist,album,track_mbid,artist_mbid,album_mbid,track_url,artist_url,album_url,track_loved,track_loved_observed_at_utc,source,fetched_at_utc\n",
    )
    .unwrap();
    assert!(csv.load().await.unwrap().is_none());

    let json = JsonStore::new(&dir.path);
    fs::write(json.path(), r#"{"schema_version":2,"scrobbles":[]}"#).unwrap();
    assert!(json.load().await.is_err());

    fs::write(
        json.path(),
        r#"{"schema_version":1,"scrobbles":[{"schema_version":1,"timestamp_utc":100,"title":"Track","artist":"Artist","album":null,"track_mbid":null,"artist_mbid":null,"album_mbid":null,"track_url":null,"artist_url":null,"album_url":null,"track_loved":null,"track_loved_observed_at_utc":null,"source":"other","fetched_at_utc":"1970-01-01T00:01:40Z"}]}"#,
    )
    .unwrap();
    assert!(json.load().await.is_err());
}

#[tokio::test]
async fn failed_append_rolls_back_catalog_and_scrobble_writes() {
    let dir = TempDir::new();
    let store = SqliteStore::new(&dir.path);
    store.ensure_ready().await.unwrap();

    let result = store
        .append(std::slice::from_ref(&scrobble(100, "Rollback")), Some(999))
        .await;
    assert!(result.is_err());

    let pool = store.pool().await.unwrap();
    for query in [
        "SELECT COUNT(*) FROM artists",
        "SELECT COUNT(*) FROM albums",
        "SELECT COUNT(*) FROM tracks",
        "SELECT COUNT(*) FROM scrobbles",
    ] {
        let count: i64 = sqlx::query_scalar(query).fetch_one(&pool).await.unwrap();
        assert_eq!(count, 0, "query {query} was not rolled back");
    }
}

#[cfg(unix)]
#[test]
fn config_file_and_parent_directory_are_private() {
    use std::os::unix::fs::PermissionsExt;

    use rustfm_scraper::application::config::{Config, StorageFormat};
    use rustfm_scraper::application::ports::ConfigStore;
    use rustfm_scraper::infrastructure::config::FileConfigStore;

    let dir = TempDir::new();
    let path = dir.path.join("nested/config.json");
    let store = FileConfigStore::new(&path);
    store
        .save(&Config::new(
            "secret-key".into(),
            "tester".into(),
            StorageFormat::Sqlite,
        ))
        .unwrap();
    assert_eq!(
        fs::metadata(&path).unwrap().permissions().mode() & 0o777,
        0o600
    );
    assert_eq!(
        fs::metadata(path.parent().unwrap())
            .unwrap()
            .permissions()
            .mode()
            & 0o777,
        0o700
    );

    fs::set_permissions(&path, fs::Permissions::from_mode(0o644)).unwrap();
    assert!(store.load().is_ok());
    assert_eq!(
        fs::metadata(&path).unwrap().permissions().mode() & 0o777,
        0o600
    );
}

#[tokio::test]
async fn sqlite_export_ledger_enforces_status_counts_and_uniqueness() {
    let dir = TempDir::new();
    let store = SqliteStore::new(&dir.path);
    store.ensure_ready().await.unwrap();
    store
        .append(std::slice::from_ref(&scrobble(100, "Track")), None)
        .await
        .unwrap();
    let pool = store.pool().await.unwrap();
    let scrobble_id: i64 = sqlx::query_scalar("SELECT id FROM scrobbles LIMIT 1")
        .fetch_one(&pool)
        .await
        .unwrap();

    let valid_run = sqlx::query(
        "INSERT INTO export_runs (destination, destination_account, mode, status, started_at, finished_at, items_seen, items_sent)
         VALUES ('test', 'account', 'full', 'succeeded', 1, 2, 1, 1)",
    )
    .execute(&pool)
    .await;
    assert!(valid_run.is_ok());
    let invalid_run = sqlx::query(
        "INSERT INTO export_runs (destination, destination_account, mode, status, started_at, finished_at, items_seen, items_sent)
         VALUES ('test', 'account', 'full', 'succeeded', 1, 2, 1, 2)",
    )
    .execute(&pool)
    .await;
    assert!(invalid_run.is_err());

    let invalid_item = sqlx::query(
        "INSERT INTO export_items (destination, destination_account, source_scrobble_id, status, updated_at)
         VALUES ('test', 'account', ?1, 'unknown', 1)",
    )
    .bind(scrobble_id)
    .execute(&pool)
    .await;
    assert!(invalid_item.is_err());

    sqlx::query(
        "INSERT INTO export_items (destination, destination_account, source_scrobble_id, status, updated_at, sent_at)
         VALUES ('test', 'account', ?1, 'sent', 1, 1)",
    )
    .bind(scrobble_id)
    .execute(&pool)
    .await
    .unwrap();
    let duplicate = sqlx::query(
        "INSERT INTO export_items (destination, destination_account, source_scrobble_id, status, updated_at, sent_at)
         VALUES ('test', 'account', ?1, 'sent', 1, 1)",
    )
    .bind(scrobble_id)
    .execute(&pool)
    .await;
    assert!(duplicate.is_err());
    pool.close().await;
}

#[tokio::test]
async fn export_readers_reject_malformed_rows_versions_and_fields() {
    let dir = TempDir::new();
    let header = "schema_version,timestamp_utc,title,artist,album,track_mbid,artist_mbid,album_mbid,track_url,artist_url,album_url,track_loved,track_loved_observed_at_utc,source,fetched_at_utc";
    let csv = CsvStore::new(&dir.path);
    for row in [
        "2,100,Track,Artist,Album,,,,,,,false,2021-01-10T12:00:00Z,lastfm,2021-01-10T12:00:00Z",
        "1,not-a-timestamp,Track,Artist,Album,,,,,,,false,2021-01-10T12:00:00Z,lastfm,2021-01-10T12:00:00Z",
        "1,100,Track,Artist,Album,not-a-mbid,,,,,,false,2021-01-10T12:00:00Z,lastfm,2021-01-10T12:00:00Z",
    ] {
        fs::write(csv.path(), format!("{header}\n{row}\n")).unwrap();
        assert!(
            csv.load().await.is_err(),
            "CSV row should be rejected: {row}"
        );
    }

    let json = JsonStore::new(&dir.path);
    let valid = serde_json::json!({
        "schema_version": 1,
        "scrobbles": [{
            "schema_version": 1,
            "timestamp_utc": 100,
            "title": "Track",
            "artist": "Artist",
            "album": null,
            "track_mbid": null,
            "artist_mbid": null,
            "album_mbid": null,
            "track_url": null,
            "artist_url": null,
            "album_url": null,
            "track_loved": null,
            "track_loved_observed_at_utc": null,
            "source": "lastfm",
            "fetched_at_utc": "1970-01-01T00:01:40Z"
        }]
    });
    let mut bad_version = valid.clone();
    bad_version["scrobbles"][0]["schema_version"] = serde_json::json!(2);
    let mut bad_timestamp = valid.clone();
    bad_timestamp["scrobbles"][0]["fetched_at_utc"] = serde_json::json!("not-a-timestamp");
    let mut bad_mbid = valid.clone();
    bad_mbid["scrobbles"][0]["track_mbid"] = serde_json::json!("not-a-mbid");
    for payload in [
        serde_json::json!("{not json"),
        bad_version,
        bad_timestamp,
        bad_mbid,
    ] {
        fs::write(json.path(), serde_json::to_string(&payload).unwrap()).unwrap();
        assert!(
            json.load().await.is_err(),
            "JSON payload should be rejected: {payload}"
        );
    }
}
