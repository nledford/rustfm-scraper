use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use rustfm_scraper::application::ports::ScrobbleStore;
use rustfm_scraper::domain::{Scrobble, ScrobbleSeed};
use rustfm_scraper::infrastructure::storage::SqliteStore;

static NEXT_DIR: AtomicUsize = AtomicUsize::new(0);
const ARTIST_MBID: &str = "11111111-1111-1111-1111-111111111111";
const TRACK_MBID: &str = "22222222-2222-2222-2222-222222222222";

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "rfm-catalog-{}-{}",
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

fn scrobble(
    timestamp_utc: i64,
    title: &str,
    album: Option<&str>,
    artist_mbid: Option<&str>,
    track_mbid: Option<&str>,
    fetched_at: i64,
) -> Scrobble {
    Scrobble::new(ScrobbleSeed {
        title: title.into(),
        artist: "Artist".into(),
        album: album.map(str::to_string),
        track_mbid: track_mbid.map(str::to_string),
        artist_mbid: artist_mbid.map(str::to_string),
        album_mbid: None,
        track_url: None,
        artist_url: None,
        album_url: None,
        loved: Some(false),
        loved_observed_at: Some(fetched_at),
        timestamp_utc,
        source: "lastfm".into(),
        fetched_at_utc: fetched_at,
    })
    .unwrap()
}

#[tokio::test]
async fn mbid_arrival_merges_colliding_mbidless_catalog_children_and_duplicates() {
    let dir = TempDir::new();
    let store = SqliteStore::new(&dir.path);
    store.ensure_ready().await.unwrap();

    // MBID-bearing artist but MBID-less album/track.
    store
        .append(
            &[scrobble(
                100,
                "Track",
                Some("Album"),
                Some(ARTIST_MBID),
                None,
                10,
            )],
            None,
        )
        .await
        .unwrap();
    // Same names without any MBIDs; creates MBID-less fallback catalog rows and
    // a duplicate listening event at timestamp 100.
    store
        .append(
            &[scrobble(100, "Track", Some("Album"), None, None, 20)],
            None,
        )
        .await
        .unwrap();
    assert_eq!(
        sqlx::query_scalar::<_, i64>("SELECT COUNT(*) FROM scrobbles")
            .fetch_one(&store.pool().await.unwrap())
            .await
            .unwrap(),
        2
    );

    // MBID arrives again for the same artist; resolver must merge the
    // MBID-less artist -> album -> track chain and collapse the duplicate.
    store
        .append(
            &[scrobble(
                300,
                "Track",
                Some("Album"),
                Some(ARTIST_MBID),
                Some(TRACK_MBID),
                30,
            )],
            None,
        )
        .await
        .unwrap();

    let pool = store.pool().await.unwrap();
    let artists: Vec<(i64, Option<String>)> =
        sqlx::query_as("SELECT id, mbid FROM artists ORDER BY id")
            .fetch_all(&pool)
            .await
            .unwrap();
    let albums: Vec<(i64, String, Option<String>)> =
        sqlx::query_as("SELECT id, title, mbid FROM albums ORDER BY id")
            .fetch_all(&pool)
            .await
            .unwrap();
    let tracks: Vec<(i64, String, Option<String>)> =
        sqlx::query_as("SELECT id, title, mbid FROM tracks ORDER BY id")
            .fetch_all(&pool)
            .await
            .unwrap();
    let scrobbles: Vec<(i64, i64)> =
        sqlx::query_as("SELECT track_id, scrobbled_at FROM scrobbles ORDER BY scrobbled_at")
            .fetch_all(&pool)
            .await
            .unwrap();
    let merges: Vec<(String, i64, i64)> = sqlx::query_as(
        "SELECT entity_type, from_id, to_id FROM catalog_merges ORDER BY entity_type, id",
    )
    .fetch_all(&pool)
    .await
    .unwrap();

    assert_eq!(artists.len(), 1);
    assert_eq!(artists[0].1.as_deref(), Some(ARTIST_MBID));
    assert_eq!(albums.len(), 1);
    assert_eq!(tracks.len(), 1);
    assert_eq!(tracks[0].2.as_deref(), Some(TRACK_MBID));
    assert_eq!(scrobbles, vec![(tracks[0].0, 100), (tracks[0].0, 300)]);
    assert_eq!(merges.len(), 3);
    assert!(merges.iter().any(|(entity, _, _)| entity == "artist"));
    assert!(merges.iter().any(|(entity, _, _)| entity == "album"));
    assert!(merges.iter().any(|(entity, _, _)| entity == "track"));
}

#[tokio::test]
async fn mbidless_track_gaining_album_reuses_existing_track() {
    let dir = TempDir::new();
    let store = SqliteStore::new(&dir.path);
    store.ensure_ready().await.unwrap();

    store
        .append(&[scrobble(100, "Track", None, None, None, 10)], None)
        .await
        .unwrap();
    store
        .append(
            &[scrobble(200, "Track", Some("Album"), None, None, 20)],
            None,
        )
        .await
        .unwrap();

    let pool = store.pool().await.unwrap();
    let track_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM tracks")
        .fetch_one(&pool)
        .await
        .unwrap();
    let scrobble_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM scrobbles")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(track_count, 1);
    assert_eq!(scrobble_count, 2);
}

#[tokio::test]
async fn catalog_metadata_updates_without_downgrading_known_mbid_or_url() {
    let dir = TempDir::new();
    let store = SqliteStore::new(&dir.path);
    store.ensure_ready().await.unwrap();

    let with_metadata = Scrobble::new(ScrobbleSeed {
        title: "Track".into(),
        artist: "Artist".into(),
        album: Some("Album".into()),
        track_mbid: Some(TRACK_MBID.into()),
        artist_mbid: Some(ARTIST_MBID.into()),
        album_mbid: None,
        track_url: Some("https://last.fm/track".into()),
        artist_url: Some("https://last.fm/artist".into()),
        album_url: None,
        loved: Some(true),
        loved_observed_at: Some(10),
        timestamp_utc: 100,
        source: "lastfm".into(),
        fetched_at_utc: 10,
    })
    .unwrap();
    store.append(&[with_metadata], None).await.unwrap();

    let without_metadata = Scrobble::new(ScrobbleSeed {
        title: "Track".into(),
        artist: "Artist".into(),
        album: Some("Album".into()),
        track_mbid: Some(TRACK_MBID.into()),
        artist_mbid: Some(ARTIST_MBID.into()),
        album_mbid: None,
        track_url: None,
        artist_url: None,
        album_url: None,
        loved: None,
        loved_observed_at: None,
        timestamp_utc: 200,
        source: "lastfm".into(),
        fetched_at_utc: 20,
    })
    .unwrap();
    store.append(&[without_metadata], None).await.unwrap();

    let pool = store.pool().await.unwrap();
    let (track_url, loved, touched): (Option<String>, Option<i64>, i64) =
        sqlx::query_as("SELECT url, loved, loved_observed_at FROM tracks WHERE mbid = ?1")
            .bind(TRACK_MBID)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(track_url.as_deref(), Some("https://last.fm/track"));
    assert_eq!(loved, Some(1));
    assert_eq!(touched, 10);
}

#[tokio::test]
async fn mbid_arrival_with_album_reuses_mbidless_null_album_track() {
    let dir = TempDir::new();
    let store = SqliteStore::new(&dir.path);
    store.ensure_ready().await.unwrap();

    let null_album = Scrobble::new(ScrobbleSeed {
        title: "Track".into(),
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
        timestamp_utc: 100,
        source: "lastfm".into(),
        fetched_at_utc: 10,
    })
    .unwrap();
    store.append(&[null_album], None).await.unwrap();
    store
        .append(
            &[scrobble(
                200,
                "Track",
                Some("Album"),
                None,
                Some(TRACK_MBID),
                20,
            )],
            None,
        )
        .await
        .unwrap();

    let pool = store.pool().await.unwrap();
    let tracks: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM tracks")
        .fetch_one(&pool)
        .await
        .unwrap();
    let scrobbles: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM scrobbles")
        .fetch_one(&pool)
        .await
        .unwrap();
    let (album_id, mbid): (Option<i64>, Option<String>) =
        sqlx::query_as("SELECT album_id, mbid FROM tracks")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(tracks, 1);
    assert_eq!(scrobbles, 2);
    assert!(album_id.is_some());
    assert_eq!(mbid.as_deref(), Some(TRACK_MBID));
}

#[tokio::test]
async fn merge_preserves_earlier_fetched_scrobble_provenance() {
    let dir = TempDir::new();
    let store = SqliteStore::new(&dir.path);
    store.ensure_ready().await.unwrap();

    store
        .append(
            &[scrobble(
                100,
                "Track",
                Some("Album"),
                Some(ARTIST_MBID),
                Some(TRACK_MBID),
                10,
            )],
            None,
        )
        .await
        .unwrap();
    store
        .append(
            &[scrobble(100, "Track", Some("Album"), None, None, 5)],
            None,
        )
        .await
        .unwrap();
    store
        .append(
            &[scrobble(
                200,
                "Track",
                Some("Album"),
                Some(ARTIST_MBID),
                Some(TRACK_MBID),
                30,
            )],
            None,
        )
        .await
        .unwrap();

    let pool = store.pool().await.unwrap();
    let rows: Vec<(i64, i64, i64)> =
        sqlx::query_as("SELECT id, scrobbled_at, fetched_at FROM scrobbles ORDER BY scrobbled_at")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].1, 100);
    assert_eq!(rows[0].2, 5);
    assert_eq!(rows[1].1, 200);
}

#[tokio::test]
async fn album_merge_does_not_merge_tracks_from_different_artists() {
    const ALBUM_MBID: &str = "33333333-3333-3333-3333-333333333333";
    let dir = TempDir::new();
    let store = SqliteStore::new(&dir.path);
    store.ensure_ready().await.unwrap();

    let make = |artist: &str, album_mbid: Option<&str>, timestamp: i64| {
        Scrobble::new(ScrobbleSeed {
            title: "Song".into(),
            artist: artist.into(),
            album: Some("Shared Album".into()),
            track_mbid: None,
            artist_mbid: None,
            album_mbid: album_mbid.map(str::to_string),
            track_url: None,
            artist_url: None,
            album_url: None,
            loved: None,
            loved_observed_at: None,
            timestamp_utc: timestamp,
            source: "lastfm".into(),
            fetched_at_utc: timestamp,
        })
        .unwrap()
    };

    store
        .append(&[make("Artist A", Some(ALBUM_MBID), 100)], None)
        .await
        .unwrap();
    store
        .append(&[make("Artist B", None, 200)], None)
        .await
        .unwrap();
    store
        .append(&[make("Artist B", Some(ALBUM_MBID), 300)], None)
        .await
        .unwrap();

    let pool = store.pool().await.unwrap();
    let rows: Vec<(String, String)> = sqlx::query_as(
        "SELECT a.name, t.title FROM tracks t JOIN artists a ON a.id = t.artist_id ORDER BY a.name",
    )
    .fetch_all(&pool)
    .await
    .unwrap();
    assert_eq!(
        rows,
        vec![
            ("Artist A".to_string(), "Song".to_string()),
            ("Artist B".to_string(), "Song".to_string()),
        ]
    );
    let album_ids: Vec<Option<i64>> = sqlx::query_scalar("SELECT album_id FROM tracks")
        .fetch_all(&pool)
        .await
        .unwrap();
    assert_eq!(album_ids.len(), 2);
    assert_eq!(album_ids[0], album_ids[1]);
}
