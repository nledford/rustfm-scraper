use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use rustfm_scraper::application::ports::ScrobbleStore;
use rustfm_scraper::domain::{DomainError, Scrobble, ScrobbleSeed, normalize_mbid};
use rustfm_scraper::infrastructure::storage::{ScrobbleRecord, SqliteStore};

static NEXT_DIR: AtomicUsize = AtomicUsize::new(0);
const FETCHED_AT: i64 = 1_609_459_260;
const LOVED_OBSERVED_AT: i64 = 1_609_459_250;
const TRACK_MBID_UPPER: &str = "AAAAAAAA-AAAA-AAAA-AAAA-AAAAAAAAAAAA";
const ARTIST_MBID_UPPER: &str = "BBBBBBBB-BBBB-BBBB-BBBB-BBBBBBBBBBBB";
const ALBUM_MBID_UPPER: &str = "CCCCCCCC-CCCC-CCCC-CCCC-CCCCCCCCCCCC";
const TRACK_MBID: &str = "aaaaaaaa-aaaa-aaaa-aaaa-aaaaaaaaaaaa";
const ARTIST_MBID: &str = "bbbbbbbb-bbbb-bbbb-bbbb-bbbbbbbbbbbb";
const ALBUM_MBID: &str = "cccccccc-cccc-cccc-cccc-cccccccccccc";

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "rfm-mbid-{}-{}",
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

fn sample() -> Scrobble {
    Scrobble::new(ScrobbleSeed {
        title: "Track".into(),
        artist: "Artist".into(),
        album: Some("Album".into()),
        track_mbid: Some(TRACK_MBID_UPPER.into()),
        artist_mbid: Some(ARTIST_MBID_UPPER.into()),
        album_mbid: Some(ALBUM_MBID_UPPER.into()),
        track_url: Some("https://last.fm/track".into()),
        artist_url: Some("https://last.fm/artist".into()),
        album_url: Some("https://last.fm/album".into()),
        loved: Some(true),
        loved_observed_at: Some(LOVED_OBSERVED_AT),
        timestamp_utc: 1_609_459_200,
        source: "lastfm".into(),
        fetched_at_utc: FETCHED_AT,
    })
    .unwrap()
}

fn mbidless(timestamp_utc: i64, title: &str, artist: &str, album: &str) -> Scrobble {
    Scrobble::new(ScrobbleSeed {
        title: title.into(),
        artist: artist.into(),
        album: Some(album.into()),
        track_mbid: None,
        artist_mbid: None,
        album_mbid: None,
        track_url: None,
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

#[test]
fn mbid_normalization_accepts_uuid_and_rejects_invalid_values() {
    assert_eq!(normalize_mbid("  ").unwrap(), None);
    assert_eq!(
        normalize_mbid(TRACK_MBID_UPPER).unwrap().as_deref(),
        Some(TRACK_MBID)
    );
    for invalid in [
        "mbid-123",
        "not-a-uuid",
        "111111111111111111111111111111111111",
        "11111111-1111-1111-1111-11111111111g",
    ] {
        assert!(
            matches!(normalize_mbid(invalid), Err(DomainError::InvalidMbid(_))),
            "expected `{invalid}` to be rejected"
        );
    }
}

#[test]
fn record_roundtrips_schema_version_1_json_and_csv() {
    let scrobble = sample();
    let record = ScrobbleRecord::from_scrobble(&scrobble).unwrap();
    assert_eq!(record.schema_version, 1);
    assert_eq!(record.track_mbid.as_deref(), Some(TRACK_MBID));
    assert_eq!(record.artist_mbid.as_deref(), Some(ARTIST_MBID));
    assert_eq!(record.album_mbid.as_deref(), Some(ALBUM_MBID));
    assert_eq!(record.track_loved, Some(true));

    let value = serde_json::to_value(&record).unwrap();
    assert_eq!(value["schema_version"], 1);
    assert_eq!(value["track_mbid"], TRACK_MBID);
    let json = serde_json::to_string(&record).unwrap();
    let json_record: ScrobbleRecord = serde_json::from_str(&json).unwrap();
    assert_eq!(json_record.into_scrobble().unwrap(), scrobble);

    let mut writer = csv::Writer::from_writer(vec![]);
    writer.serialize(&record).unwrap();
    let data = String::from_utf8(writer.into_inner().unwrap()).unwrap();
    let header = data.lines().next().unwrap();
    assert_eq!(
        header,
        "schema_version,timestamp_utc,title,artist,album,track_mbid,artist_mbid,album_mbid,track_url,artist_url,album_url,track_loved,track_loved_observed_at_utc,source,fetched_at_utc"
    );
    let mut reader = csv::Reader::from_reader(data.as_bytes());
    let csv_record: ScrobbleRecord = reader.deserialize().next().unwrap().unwrap();
    assert_eq!(csv_record.schema_version, 1);
    assert_eq!(csv_record.into_scrobble().unwrap(), scrobble);
}

#[test]
fn record_roundtrips_absent_loved_and_optional_metadata() {
    let scrobble = Scrobble::new(ScrobbleSeed {
        title: "Plain".into(),
        artist: "Artist".into(),
        album: None,
        track_mbid: None,
        artist_mbid: None,
        album_mbid: None,
        track_url: None,
        artist_url: None,
        album_url: None,
        loved: None,
        loved_observed_at: None,
        timestamp_utc: 1_609_459_200,
        source: "import".into(),
        fetched_at_utc: FETCHED_AT,
    })
    .unwrap();
    let record = ScrobbleRecord::from_scrobble(&scrobble).unwrap();
    assert_eq!(record.track_loved, None);
    assert_eq!(record.track_loved_observed_at_utc, None);

    let value = serde_json::to_value(&record).unwrap();
    assert!(value["track_loved"].is_null());
    assert!(value["track_loved_observed_at_utc"].is_null());
    let json_record: ScrobbleRecord =
        serde_json::from_str(&serde_json::to_string(&record).unwrap()).unwrap();
    assert_eq!(json_record.into_scrobble().unwrap(), scrobble);

    let mut writer = csv::Writer::from_writer(vec![]);
    writer.serialize(&record).unwrap();
    let data = String::from_utf8(writer.into_inner().unwrap()).unwrap();
    let mut reader = csv::Reader::from_reader(data.as_bytes());
    let csv_record: ScrobbleRecord = reader.deserialize().next().unwrap().unwrap();
    assert_eq!(csv_record.into_scrobble().unwrap(), scrobble);

    let inconsistent = Scrobble::new(ScrobbleSeed {
        title: "Plain".into(),
        artist: "Artist".into(),
        album: None,
        track_mbid: None,
        artist_mbid: None,
        album_mbid: None,
        track_url: None,
        artist_url: None,
        album_url: None,
        loved: Some(false),
        loved_observed_at: None,
        timestamp_utc: 1_609_459_200,
        source: "import".into(),
        fetched_at_utc: FETCHED_AT,
    });
    assert!(matches!(
        inconsistent,
        Err(DomainError::InvalidLovedObservation)
    ));
}

#[tokio::test]
async fn sqlite_persists_mbids_urls_and_loved_absence_and_presence() {
    let dir = TempDir::new();
    let store = SqliteStore::new(&dir.path);
    store.ensure_ready().await.unwrap();

    let unloved = mbidless(1_609_459_300, "Unloved", "Other Artist", "Other Album");
    let result = store.append(&[sample(), unloved], None).await.unwrap();
    assert_eq!(result.added, 2);
    assert_eq!(result.total, 2);

    let loaded = store.load().await.unwrap().unwrap();
    assert_eq!(loaded.len(), 2);
    let track_scrobble = loaded
        .iter()
        .find(|scrobble| scrobble.title() == "Track")
        .unwrap();
    assert_eq!(track_scrobble.track_mbid(), Some(TRACK_MBID));
    assert_eq!(track_scrobble.artist_mbid(), Some(ARTIST_MBID));
    assert_eq!(track_scrobble.album_mbid(), Some(ALBUM_MBID));
    assert_eq!(track_scrobble.track_url(), Some("https://last.fm/track"));
    assert_eq!(track_scrobble.artist_url(), Some("https://last.fm/artist"));
    assert_eq!(track_scrobble.album_url(), Some("https://last.fm/album"));
    assert_eq!(track_scrobble.loved(), Some(true));
    assert_eq!(track_scrobble.loved_observed_at(), Some(LOVED_OBSERVED_AT));
    assert_eq!(track_scrobble.source(), "lastfm");
    assert_eq!(track_scrobble.fetched_at_utc(), FETCHED_AT);

    let unloved_scrobble = loaded
        .iter()
        .find(|scrobble| scrobble.title() == "Unloved")
        .unwrap();
    assert_eq!(unloved_scrobble.track_mbid(), None);
    assert_eq!(unloved_scrobble.artist_mbid(), None);
    assert_eq!(unloved_scrobble.album_mbid(), None);
    assert_eq!(unloved_scrobble.track_url(), None);
    assert_eq!(unloved_scrobble.loved(), None);
    assert_eq!(unloved_scrobble.loved_observed_at(), None);

    let pool = store.pool().await.unwrap();
    let artist: (Option<String>, String, Option<String>) =
        sqlx::query_as("SELECT mbid, name, url FROM artists WHERE name = 'Artist'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(
        artist,
        (
            Some(ARTIST_MBID.to_string()),
            "Artist".to_string(),
            Some("https://last.fm/artist".to_string()),
        )
    );

    let album: (Option<String>, String, Option<String>) =
        sqlx::query_as("SELECT mbid, title, url FROM albums WHERE title = 'Album'")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(
        album,
        (
            Some(ALBUM_MBID.to_string()),
            "Album".to_string(),
            Some("https://last.fm/album".to_string()),
        )
    );

    let track: (
        Option<String>,
        String,
        Option<String>,
        Option<i64>,
        Option<i64>,
    ) = sqlx::query_as(
        "SELECT mbid, title, url, loved, loved_observed_at FROM tracks WHERE title = 'Track'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        track,
        (
            Some(TRACK_MBID.to_string()),
            "Track".to_string(),
            Some("https://last.fm/track".to_string()),
            Some(1),
            Some(LOVED_OBSERVED_AT),
        )
    );

    let unloved_track: (Option<String>, Option<String>, Option<i64>, Option<i64>) = sqlx::query_as(
        "SELECT mbid, url, loved, loved_observed_at FROM tracks WHERE title = 'Unloved'",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(unloved_track, (None, None, None, None));
}

#[tokio::test]
async fn sqlite_upgrades_mbidless_track_when_mbid_arrives_and_ignores_duplicates() {
    let dir = TempDir::new();
    let store = SqliteStore::new(&dir.path);
    store.ensure_ready().await.unwrap();

    let first = mbidless(100, "Song", "Artist", "Album");
    assert_eq!(
        store
            .append(std::slice::from_ref(&first), None)
            .await
            .unwrap()
            .total,
        1
    );

    let with_mbid = Scrobble::new(ScrobbleSeed {
        title: "Song".into(),
        artist: "Artist".into(),
        album: Some("Album".into()),
        track_mbid: Some(TRACK_MBID_UPPER.into()),
        artist_mbid: None,
        album_mbid: None,
        track_url: Some("https://last.fm/song".into()),
        artist_url: None,
        album_url: None,
        loved: None,
        loved_observed_at: None,
        timestamp_utc: 200,
        source: "lastfm".into(),
        fetched_at_utc: FETCHED_AT,
    })
    .unwrap();
    let result = store
        .append(std::slice::from_ref(&with_mbid), None)
        .await
        .unwrap();
    assert_eq!(result.added, 1);
    assert_eq!(result.total, 2);

    let duplicate = store.append(&[with_mbid], None).await.unwrap();
    assert_eq!(duplicate.added, 0);
    assert_eq!(duplicate.total, 2);

    let pool = store.pool().await.unwrap();
    let track_rows: Vec<(Option<String>, Option<String>)> =
        sqlx::query_as("SELECT mbid, url FROM tracks WHERE title = 'Song'")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(
        track_rows,
        vec![(
            Some(TRACK_MBID.to_string()),
            Some("https://last.fm/song".to_string())
        )]
    );
    let scrobble_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM scrobbles")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(scrobble_count, 2);

    let loaded = store.load().await.unwrap().unwrap();
    assert_eq!(loaded.len(), 2);
    assert!(
        loaded
            .iter()
            .all(|scrobble| scrobble.track_mbid() == Some(TRACK_MBID))
    );
}
