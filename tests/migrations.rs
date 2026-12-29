use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use sqlx::SqlitePool;

use rustfm_scraper::application::ports::{
    AccountMismatch, FetchRunFinish, FetchRunStart, FetchStatus, ScrobbleStore,
};
use rustfm_scraper::domain::{Scrobble, ScrobbleSeed, UserProfile};
use rustfm_scraper::infrastructure::storage::SqliteStore;

type ProfileRow = (
    Option<String>,
    String,
    Option<String>,
    Option<i64>,
    Option<i32>,
    Option<i64>,
    i64,
);
type FetchRunStartRow = (
    String,
    i64,
    Option<i64>,
    Option<i64>,
    Option<i64>,
    Option<i32>,
    Option<String>,
);
type FetchRunCountsRow = (
    i64,
    Option<i64>,
    Option<i64>,
    Option<i32>,
    i64,
    i64,
    Option<String>,
);
type FetchRunFinishedRow = (
    String,
    Option<i64>,
    i64,
    Option<i64>,
    Option<i64>,
    i64,
    i64,
    Option<String>,
);

static NEXT_DIR: AtomicUsize = AtomicUsize::new(0);
const FETCHED_AT: i64 = 1_700_000_000;

struct TempDir {
    path: PathBuf,
}

impl TempDir {
    fn new() -> Self {
        let path = std::env::temp_dir().join(format!(
            "rfm-migrations-{}-{}",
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

fn scrobble(timestamp_utc: i64, title: &str, track_mbid: Option<&str>) -> Scrobble {
    Scrobble::new(ScrobbleSeed {
        title: title.into(),
        artist: "Artist".into(),
        album: Some("Album".into()),
        track_mbid: track_mbid.map(str::to_string),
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

fn profile(
    lastfm_id: Option<&str>,
    name: &str,
    play_count: i32,
    profile_url: Option<&str>,
    registered_at: Option<i64>,
) -> UserProfile {
    UserProfile {
        lastfm_id: lastfm_id.map(str::to_string),
        name: name.into(),
        play_count,
        profile_url: profile_url.map(str::to_string),
        registered_at,
    }
}

async fn object_exists(pool: &SqlitePool, object_type: &str, name: &str) -> bool {
    let count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM sqlite_master WHERE type = ?1 AND name = ?2")
            .bind(object_type)
            .bind(name)
            .fetch_one(pool)
            .await
            .unwrap();
    count > 0
}

async fn applied_versions(pool: &SqlitePool) -> Vec<i64> {
    sqlx::query_scalar("SELECT version FROM _sqlx_migrations ORDER BY version")
        .fetch_all(pool)
        .await
        .unwrap()
}

#[tokio::test]
async fn fresh_database_has_schema_tables_indexes_and_no_legacy_views() {
    let dir = TempDir::new();
    let store = SqliteStore::new(&dir.path);

    store.ensure_ready().await.unwrap();
    let pool = store.pool().await.unwrap();

    for table in [
        "profile",
        "artists",
        "albums",
        "tracks",
        "fetch_runs",
        "scrobbles",
        "catalog_merges",
        "export_runs",
        "export_items",
    ] {
        assert!(
            object_exists(&pool, "table", table).await,
            "missing table `{table}`"
        );
    }

    let views: Vec<String> =
        sqlx::query_scalar("SELECT name FROM sqlite_master WHERE type = 'view'")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert!(views.is_empty(), "unexpected legacy views: {views:?}");
    assert!(!object_exists(&pool, "view", "scrobbles_local").await);
    assert!(!object_exists(&pool, "view", "all_dates").await);

    for index in [
        "artists_mbid_key",
        "artists_mbidless_name_key",
        "artists_name_key_idx",
        "albums_mbid_key",
        "albums_mbidless_artist_title_key",
        "albums_artist_id_idx",
        "albums_title_key_idx",
        "tracks_mbid_key",
        "tracks_mbidless_with_album_key",
        "tracks_mbidless_without_album_key",
        "tracks_artist_id_idx",
        "tracks_album_id_idx",
        "tracks_title_key_idx",
        "fetch_runs_started_at_idx",
        "scrobbles_scrobbled_at_idx",
        "catalog_merges_entity_idx",
        "export_runs_destination_started_idx",
        "export_items_destination_status_idx",
    ] {
        assert!(
            object_exists(&pool, "index", index).await,
            "missing index `{index}`"
        );
    }

    let scrobble_columns: Vec<String> =
        sqlx::query_scalar("SELECT name FROM pragma_table_info('scrobbles')")
            .fetch_all(&pool)
            .await
            .unwrap();
    for column in [
        "track_id",
        "scrobbled_at",
        "source",
        "fetch_id",
        "fetched_at",
    ] {
        assert!(
            scrobble_columns.iter().any(|name| name == column),
            "missing scrobbles column `{column}`"
        );
    }
    assert!(!scrobble_columns.iter().any(|name| name == "track"));

    let track_columns: Vec<String> =
        sqlx::query_scalar("SELECT name FROM pragma_table_info('tracks')")
            .fetch_all(&pool)
            .await
            .unwrap();
    for column in [
        "artist_id",
        "album_id",
        "mbid",
        "title",
        "title_key",
        "url",
        "loved",
        "loved_observed_at",
    ] {
        assert!(
            track_columns.iter().any(|name| name == column),
            "missing tracks column `{column}`"
        );
    }

    assert_eq!(applied_versions(&pool).await, vec![1, 2]);
}

#[tokio::test]
async fn repeated_pool_creation_is_idempotent() {
    let dir = TempDir::new();
    let store = SqliteStore::new(&dir.path);

    for _ in 0..3 {
        let pool = store.pool().await.unwrap();
        assert_eq!(applied_versions(&pool).await, vec![1, 2]);
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM _sqlx_migrations")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(count, 2);
    }

    store.ensure_ready().await.unwrap();
    let pool = store.pool().await.unwrap();
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM _sqlx_migrations")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(count, 2);

    store.close().await.unwrap();
    let reopened = SqliteStore::new(&dir.path);
    reopened.ensure_ready().await.unwrap();
    let pool = reopened.pool().await.unwrap();
    assert_eq!(applied_versions(&pool).await, vec![1, 2]);
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM _sqlx_migrations")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(count, 2);
    reopened.close().await.unwrap();
}

#[tokio::test]
async fn profile_reconciliation_creates_updates_and_rejects_mismatch() {
    let dir = TempDir::new();
    let store = SqliteStore::new(&dir.path);
    store.ensure_ready().await.unwrap();

    let alice = profile(
        Some("user-1"),
        "alice",
        42,
        Some("https://example.invalid/alice"),
        Some(100),
    );
    store.reconcile_profile(&alice, 500).await.unwrap();

    let pool = store.pool().await.unwrap();
    let row: ProfileRow = sqlx::query_as(
        "SELECT lastfm_id, username, profile_url, registered_at, last_play_count, profile_fetched_at, updated_at FROM profile WHERE id = 1",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        row,
        (
            Some("user-1".to_string()),
            "alice".to_string(),
            Some("https://example.invalid/alice".to_string()),
            Some(100),
            Some(42),
            Some(500),
            500,
        )
    );

    let renamed = profile(
        Some("user-1"),
        "alice-renamed",
        50,
        Some("https://example.invalid/alice-renamed"),
        None,
    );
    store.reconcile_profile(&renamed, 600).await.unwrap();
    let updated: ProfileRow = sqlx::query_as(
        "SELECT lastfm_id, username, profile_url, registered_at, last_play_count, profile_fetched_at, updated_at FROM profile WHERE id = 1",
    )
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        updated,
        (
            Some("user-1".to_string()),
            "alice-renamed".to_string(),
            Some("https://example.invalid/alice-renamed".to_string()),
            Some(100),
            Some(50),
            Some(600),
            600,
        )
    );

    let mismatch = profile(Some("user-2"), "alice-renamed", 50, None, None);
    let err = store.reconcile_profile(&mismatch, 700).await.unwrap_err();
    let mismatch = err
        .downcast_ref::<AccountMismatch>()
        .expect("expected AccountMismatch");
    assert_eq!(mismatch.stored.as_deref(), Some("user-1"));
    assert_eq!(mismatch.fetched.as_deref(), Some("user-2"));

    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM profile")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(count, 1);
}

#[tokio::test]
async fn profile_reconciliation_without_lastfm_id_matches_by_username() {
    let dir = TempDir::new();
    let store = SqliteStore::new(&dir.path);
    store.ensure_ready().await.unwrap();

    store
        .reconcile_profile(&profile(None, "bob", 1, None, None), 100)
        .await
        .unwrap();
    store
        .reconcile_profile(&profile(Some("bob-id"), "bob", 2, None, None), 200)
        .await
        .unwrap();

    let pool = store.pool().await.unwrap();
    let (stored_id, stored_name): (Option<String>, String) =
        sqlx::query_as("SELECT lastfm_id, username FROM profile WHERE id = 1")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(stored_id.as_deref(), Some("bob-id"));
    assert_eq!(stored_name, "bob");

    let err = store
        .reconcile_profile(&profile(None, "different", 2, None, None), 300)
        .await
        .unwrap_err();
    assert!(err.downcast_ref::<AccountMismatch>().is_some());
}

#[tokio::test]
async fn append_deduplicates_same_track_and_timestamp() {
    let dir = TempDir::new();
    let store = SqliteStore::new(&dir.path);
    store.ensure_ready().await.unwrap();

    let first = scrobble(1_000, "Track", None);
    let result = store
        .append(std::slice::from_ref(&first), None)
        .await
        .unwrap();
    assert_eq!(result.added, 1);
    assert_eq!(result.total, 1);

    let duplicate = store
        .append(std::slice::from_ref(&first), None)
        .await
        .unwrap();
    assert_eq!(duplicate.added, 0);
    assert_eq!(duplicate.total, 1);

    let same_time_other_track = store
        .append(&[scrobble(1_000, "Other", None)], None)
        .await
        .unwrap();
    assert_eq!(same_time_other_track.added, 1);
    assert_eq!(same_time_other_track.total, 2);

    let loaded = store.load().await.unwrap().unwrap();
    assert_eq!(loaded.len(), 2);
    let pool = store.pool().await.unwrap();
    let scrobble_count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM scrobbles")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(scrobble_count, 2);
}

#[tokio::test]
async fn fetch_runs_record_lifecycle_and_link_scrobbles() {
    let dir = TempDir::new();
    let store = SqliteStore::new(&dir.path);
    store.ensure_ready().await.unwrap();

    let run_id = store
        .begin_fetch_run(&FetchRunStart {
            source: "lastfm".into(),
            started_at: 100,
            requested_from: Some(50),
            requested_to: Some(200),
            page_size: Some(50),
            expected_play_count: Some(10),
            app_version: Some("0.1.0".into()),
        })
        .await
        .unwrap();
    assert!(run_id > 0);

    let pool = store.pool().await.unwrap();
    let started: FetchRunStartRow = sqlx::query_as(
        "SELECT status, started_at, finished_at, requested_from, requested_to, page_size, app_version
         FROM fetch_runs WHERE id = ?1",
    )
    .bind(run_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        started,
        (
            "running".to_string(),
            100,
            None,
            Some(50),
            Some(200),
            Some(50),
            Some("0.1.0".to_string()),
        )
    );
    let started_counts: FetchRunCountsRow = sqlx::query_as(
        "SELECT pages_fetched, reported_total, reported_total_pages, expected_play_count,
                tracks_seen, tracks_added, error_code
         FROM fetch_runs WHERE id = ?1",
    )
    .bind(run_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(started_counts, (0, None, None, Some(10), 0, 0, None));

    let appended = store
        .append(&[scrobble(150, "Track", None)], Some(run_id))
        .await
        .unwrap();
    assert_eq!(appended.added, 1);
    let linked_fetch_id: Option<i64> =
        sqlx::query_scalar("SELECT fetch_id FROM scrobbles WHERE scrobbled_at = 150")
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(linked_fetch_id, Some(run_id));

    store
        .finish_fetch_run(
            run_id,
            &FetchRunFinish {
                status: FetchStatus::Succeeded,
                finished_at: 200,
                pages_fetched: 2,
                reported_total: Some(10),
                reported_total_pages: Some(2),
                tracks_seen: 5,
                tracks_added: 1,
                error_code: None,
            },
        )
        .await
        .unwrap();
    let finished: FetchRunFinishedRow = sqlx::query_as(
        "SELECT status, finished_at, pages_fetched, reported_total, reported_total_pages,
                tracks_seen, tracks_added, error_code
         FROM fetch_runs WHERE id = ?1",
    )
    .bind(run_id)
    .fetch_one(&pool)
    .await
    .unwrap();
    assert_eq!(
        finished,
        (
            "succeeded".to_string(),
            Some(200),
            2,
            Some(10),
            Some(2),
            5,
            1,
            None,
        )
    );

    let failed_run = store
        .begin_fetch_run(&FetchRunStart {
            source: "lastfm".into(),
            started_at: 300,
            requested_from: None,
            requested_to: None,
            page_size: None,
            expected_play_count: None,
            app_version: None,
        })
        .await
        .unwrap();
    store
        .finish_fetch_run(
            failed_run,
            &FetchRunFinish {
                status: FetchStatus::Failed,
                finished_at: 400,
                pages_fetched: 0,
                reported_total: None,
                reported_total_pages: None,
                tracks_seen: 0,
                tracks_added: 0,
                error_code: Some("fetch_failed".into()),
            },
        )
        .await
        .unwrap();
    let failed: (String, Option<String>) =
        sqlx::query_as("SELECT status, error_code FROM fetch_runs WHERE id = ?1")
            .bind(failed_run)
            .fetch_one(&pool)
            .await
            .unwrap();
    assert_eq!(
        failed,
        ("failed".to_string(), Some("fetch_failed".to_string()))
    );
}
