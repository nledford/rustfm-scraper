use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

use jiff::Timestamp;
use jiff::tz::TimeZone;

use rustfm_scraper::application::config::StorageFormat;
use rustfm_scraper::application::ports::ScrobbleStore;
use rustfm_scraper::domain::{History, Scrobble};
use rustfm_scraper::infrastructure::storage::{CsvStore, JsonStore, SqliteStore, Storage};

static NEXT_DIR: AtomicUsize = AtomicUsize::new(0);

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
    let local_date = Timestamp::from_second(timestamp_utc)
        .unwrap()
        .to_zoned_datetime(TimeZone::system())
        .date();
    Scrobble {
        title: title.into(),
        artist: "Artist".into(),
        album: "Album".into(),
        loved: false,
        timestamp_utc,
        local_date,
        mbid: mbid.map(str::to_string),
    }
}

async fn assert_store_contract(
    store: &impl ScrobbleStore,
    dir: &Path,
    username: &str,
    extension: &str,
) {
    store.ensure_ready(username).await.unwrap();
    assert!(store.load(username).await.unwrap().is_none());
    assert_eq!(store.most_recent(username).await.unwrap(), None);

    let history = History::new(vec![
        scrobble(100, "First", None),
        scrobble(200, "Second", Some("mbid-2")),
    ]);
    assert_eq!(store.save(username, &history).await.unwrap(), 2);
    assert!(dir.join(format!("{username}.{extension}")).exists());

    let loaded = store.load(username).await.unwrap().unwrap();
    assert_eq!(loaded.len(), 2);
    assert_eq!(loaded.as_slice()[0].title, "Second");
    assert_eq!(loaded.as_slice()[0].mbid.as_deref(), Some("mbid-2"));
    assert_eq!(store.most_recent(username).await.unwrap(), Some(200));

    let mut existing = loaded;
    let total = store
        .append(
            username,
            &mut existing,
            &[
                scrobble(200, "Second", Some("mbid-2")),
                scrobble(300, "Third", None),
            ],
        )
        .await
        .unwrap();
    assert_eq!(total, 3);
    let reloaded = store.load(username).await.unwrap().unwrap();
    assert_eq!(reloaded.len(), 3);
    assert_eq!(reloaded.as_slice()[0].title, "Third");
    assert_eq!(store.most_recent(username).await.unwrap(), Some(300));

    let replacement = History::new(vec![scrobble(400, "Only", None)]);
    assert_eq!(store.save(username, &replacement).await.unwrap(), 1);
    let replaced = store.load(username).await.unwrap().unwrap();
    assert_eq!(replaced.len(), 1);
    assert_eq!(replaced.as_slice()[0].title, "Only");
}

#[tokio::test]
async fn csv_store_satisfies_contract() {
    let dir = TempDir::new();
    assert_store_contract(&CsvStore::new(&dir.path), &dir.path, "csvuser", "csv").await;
}

#[tokio::test]
async fn json_store_satisfies_contract() {
    let dir = TempDir::new();
    assert_store_contract(&JsonStore::new(&dir.path), &dir.path, "jsonuser", "json").await;
}

#[tokio::test]
async fn sqlite_store_satisfies_contract() {
    let dir = TempDir::new();
    assert_store_contract(&SqliteStore::new(&dir.path), &dir.path, "dbuser", "db").await;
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
        store.save("factory", &history).await.unwrap();
        assert!(dir.path.join(format!("factory.{extension}")).exists());
        assert_eq!(store.load("factory").await.unwrap().unwrap().len(), 1);
    }
}
