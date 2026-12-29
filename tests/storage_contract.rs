use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use rustfm_scraper::application::config::StorageFormat;
use rustfm_scraper::application::ports::{AppendResult, ScrobbleStore};
use rustfm_scraper::domain::{History, Scrobble, ScrobbleSeed};
use rustfm_scraper::infrastructure::storage::{CsvStore, JsonStore, SqliteStore, Storage};

static NEXT_DIR: AtomicUsize = AtomicUsize::new(0);
const FETCHED_AT: i64 = 1_700_000_000;
const SECOND_MBID: &str = "22222222-2222-2222-2222-222222222222";

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "rfm-storage-contract-{}-{}",
            std::process::id(),
            NEXT_DIR.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&path).unwrap();
        Self { path }
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.path);
    }
}

fn scrobble(timestamp_utc: i64, title: &str, mbid: Option<&str>) -> Scrobble {
    Scrobble::new(ScrobbleSeed {
        title: title.into(),
        artist: "Artist".into(),
        album: Some("Album".into()),
        track_mbid: mbid.map(str::to_string),
        artist_mbid: None,
        album_mbid: None,
        track_url: None,
        artist_url: None,
        album_url: None,
        loved: Some(false),
        loved_observed_at: Some(FETCHED_AT),
        timestamp_utc,
        source: "lastfm".into(),
        fetched_at_utc: FETCHED_AT,
    })
    .unwrap()
}

fn storage_file(dir: &Path, extension: &str) -> PathBuf {
    dir.join(format!("rustfm-scraper.{extension}"))
}

async fn assert_store_contract(store: &impl ScrobbleStore, dir: &Path, extension: &str) {
    store.ensure_ready().await.unwrap();
    assert!(store.load().await.unwrap().is_none());
    assert_eq!(store.most_recent().await.unwrap(), None);

    let history = History::new(vec![
        scrobble(100, "First", None),
        scrobble(200, "Second", Some(SECOND_MBID)),
    ]);
    assert_eq!(store.save(&history, None).await.unwrap(), 2);
    assert!(storage_file(dir, extension).exists());

    let loaded = store.load().await.unwrap().unwrap();
    assert_eq!(loaded.len(), 2);
    assert_eq!(loaded.as_slice()[0].title(), "Second");
    assert_eq!(loaded.as_slice()[0].track_mbid(), Some(SECOND_MBID));
    assert_eq!(loaded.as_slice()[1].title(), "First");
    assert_eq!(loaded.as_slice()[1].track_mbid(), None);
    assert_eq!(store.most_recent().await.unwrap(), Some(200));

    let append_result = store
        .append(
            &[
                scrobble(200, "Second", Some(SECOND_MBID)),
                scrobble(300, "Third", None),
            ],
            None,
        )
        .await
        .unwrap();
    assert_eq!(append_result, AppendResult { added: 1, total: 3 });
    let reloaded = store.load().await.unwrap().unwrap();
    assert_eq!(reloaded.len(), 3);
    assert_eq!(reloaded.as_slice()[0].title(), "Third");
    assert_eq!(store.most_recent().await.unwrap(), Some(300));

    let replacement = History::new(vec![scrobble(400, "Only", None)]);
    assert_eq!(store.save(&replacement, None).await.unwrap(), 1);
    let replaced = store.load().await.unwrap().unwrap();
    assert_eq!(replaced.len(), 1);
    assert_eq!(replaced.as_slice()[0].title(), "Only");
}

#[tokio::test]
async fn csv_store_satisfies_contract() {
    let dir = TempDir::new();
    assert_store_contract(&CsvStore::new(&dir.path), &dir.path, "csv").await;
}

#[tokio::test]
async fn json_store_satisfies_contract() {
    let dir = TempDir::new();
    assert_store_contract(&JsonStore::new(&dir.path), &dir.path, "json").await;
}

#[tokio::test]
async fn sqlite_store_satisfies_contract() {
    let dir = TempDir::new();
    assert_store_contract(&SqliteStore::new(&dir.path), &dir.path, "db").await;
}

#[tokio::test]
async fn factory_selects_backend_from_storage_format() {
    let dir = TempDir::new();
    let history = History::new(vec![scrobble(10, "Track", None)]);

    for (format, extension) in [
        (StorageFormat::Csv, "csv"),
        (StorageFormat::Json, "json"),
        (StorageFormat::Sqlite, "db"),
    ] {
        let store = Storage::new(format, &dir.path);
        store.save(&history, None).await.unwrap();
        assert!(storage_file(&dir.path, extension).exists());
        assert_eq!(store.load().await.unwrap().unwrap().len(), 1);
    }
}
