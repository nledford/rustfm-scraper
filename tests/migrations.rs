use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};

use sqlx::SqlitePool;
use sqlx::sqlite::SqliteConnectOptions;
use tokio::sync::Mutex;

use rustfm_scraper::data::db;
use rustfm_scraper::domain::{History, Scrobble};

const SCROBBLES_SQL: &str = include_str!("../migrations/20210603134630_scrobbles.sql");
const ALL_DATES_SQL: &str = include_str!("../migrations/20210624134916_all_dates_view.sql");
const MBID_SQL: &str = include_str!("../migrations/20251027172000_add_metabrainz_id.sql");

static CWD_LOCK: Mutex<()> = Mutex::const_new(());
static NEXT_DIR: AtomicUsize = AtomicUsize::new(0);

struct Workspace {
    original: PathBuf,
    dir: PathBuf,
}

impl Workspace {
    fn enter() -> Self {
        let original = std::env::current_dir().unwrap();
        let dir = std::env::temp_dir().join(format!(
            "rfm-migrations-{}-{}",
            std::process::id(),
            NEXT_DIR.fetch_add(1, Ordering::Relaxed)
        ));
        std::fs::create_dir_all(&dir).unwrap();
        std::env::set_current_dir(&dir).unwrap();
        Self { original, dir }
    }
}

impl Drop for Workspace {
    fn drop(&mut self) {
        std::env::set_current_dir(&self.original).unwrap();
        std::fs::remove_dir_all(&self.dir).unwrap();
    }
}

fn sample_scrobble() -> Scrobble {
    Scrobble {
        title: "Track".into(),
        artist: "Artist".into(),
        album: "Album".into(),
        loved: true,
        timestamp_utc: 1_609_459_200,
        local_date: jiff::civil::date(2021, 1, 1),
        mbid: Some("mbid-123".into()),
    }
}

async fn create_legacy_database(username: &str, include_all_dates: bool, include_mbid: bool) {
    let options = SqliteConnectOptions::new()
        .filename(format!("{username}.db"))
        .create_if_missing(true);
    let pool = SqlitePool::connect_with(options).await.unwrap();
    sqlx::raw_sql(SCROBBLES_SQL).execute(&pool).await.unwrap();
    if include_all_dates {
        sqlx::raw_sql(ALL_DATES_SQL).execute(&pool).await.unwrap();
    }
    if include_mbid {
        sqlx::raw_sql(MBID_SQL).execute(&pool).await.unwrap();
    }
    if include_mbid {
        sqlx::query(
            "INSERT INTO scrobbles (track, artist, album, loved, timestamp_utc, mbid) VALUES ('Old', 'Artist', 'Album', 0, 100, 'existing-mbid')",
        )
        .execute(&pool)
        .await
        .unwrap();
    } else {
        sqlx::query(
            "INSERT INTO scrobbles (track, artist, album, loved, timestamp_utc) VALUES ('Old', 'Artist', 'Album', 0, 100)",
        )
        .execute(&pool)
        .await
        .unwrap();
    }
    pool.close().await;
}

async fn table_or_view_exists(pool: &SqlitePool, object_type: &str, name: &str) -> bool {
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
async fn fresh_database_has_latest_schema_and_tracks_all_migrations() {
    let _lock = CWD_LOCK.lock().await;
    let _workspace = Workspace::enter();

    db::build_sqlite_database("fresh").await.unwrap();
    let pool = db::get_sqlite_pool("fresh").await.unwrap();

    let columns: Vec<String> =
        sqlx::query_scalar("SELECT name FROM pragma_table_info('scrobbles')")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert!(columns.iter().any(|name| name == "mbid"));
    assert!(table_or_view_exists(&pool, "view", "scrobbles_local").await);
    assert!(table_or_view_exists(&pool, "view", "all_dates").await);
    assert_eq!(
        applied_versions(&pool).await,
        vec![20210603134630, 20210624134916, 20251027172000]
    );

    let history = History::new(vec![sample_scrobble()]);
    assert_eq!(db::insert_scrobbles(&history, &pool).await.unwrap(), 1);
    let rows: Vec<(String, Option<String>)> = sqlx::query_as("SELECT track, mbid FROM scrobbles")
        .fetch_all(&pool)
        .await
        .unwrap();
    assert_eq!(
        rows,
        vec![("Track".to_string(), Some("mbid-123".to_string()))]
    );

    pool.close().await;
}

#[tokio::test]
async fn legacy_database_without_mbid_upgrades_in_place_and_preserves_rows() {
    let _lock = CWD_LOCK.lock().await;
    let _workspace = Workspace::enter();

    create_legacy_database("legacy", true, false).await;

    let pool = db::get_sqlite_pool("legacy").await.unwrap();
    let rows: Vec<(String, Option<String>)> =
        sqlx::query_as("SELECT track, mbid FROM scrobbles ORDER BY timestamp_utc")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(rows, vec![("Old".to_string(), None)]);
    assert!(table_or_view_exists(&pool, "view", "scrobbles_local").await);
    assert!(table_or_view_exists(&pool, "view", "all_dates").await);
    assert_eq!(
        applied_versions(&pool).await,
        vec![20210603134630, 20210624134916, 20251027172000]
    );

    let history = History::new(vec![sample_scrobble()]);
    assert_eq!(db::insert_scrobbles(&history, &pool).await.unwrap(), 1);
    let rows: Vec<(String, Option<String>)> =
        sqlx::query_as("SELECT track, mbid FROM scrobbles ORDER BY timestamp_utc")
            .fetch_all(&pool)
            .await
            .unwrap();
    assert_eq!(
        rows,
        vec![
            ("Old".to_string(), None),
            ("Track".to_string(), Some("mbid-123".to_string()))
        ]
    );

    pool.close().await;
}

#[tokio::test]
async fn legacy_database_already_having_mbid_is_baselined_without_rerunning_alter() {
    let _lock = CWD_LOCK.lock().await;
    let _workspace = Workspace::enter();

    create_legacy_database("withmbid", true, true).await;

    let pool = db::get_sqlite_pool("withmbid").await.unwrap();
    let rows: Vec<(String, Option<String>)> = sqlx::query_as("SELECT track, mbid FROM scrobbles")
        .fetch_all(&pool)
        .await
        .unwrap();
    assert_eq!(
        rows,
        vec![("Old".to_string(), Some("existing-mbid".to_string()))]
    );
    assert_eq!(
        applied_versions(&pool).await,
        vec![20210603134630, 20210624134916, 20251027172000]
    );

    pool.close().await;
}

#[tokio::test]
async fn legacy_database_missing_later_migrations_applies_them_in_place() {
    let _lock = CWD_LOCK.lock().await;
    let _workspace = Workspace::enter();

    create_legacy_database("partial", false, false).await;

    let pool = db::get_sqlite_pool("partial").await.unwrap();
    let rows: Vec<(String, Option<String>)> = sqlx::query_as("SELECT track, mbid FROM scrobbles")
        .fetch_all(&pool)
        .await
        .unwrap();
    assert_eq!(rows, vec![("Old".to_string(), None)]);
    assert!(table_or_view_exists(&pool, "view", "all_dates").await);
    assert_eq!(
        applied_versions(&pool).await,
        vec![20210603134630, 20210624134916, 20251027172000]
    );

    pool.close().await;
}

#[tokio::test]
async fn repeated_pool_creation_is_idempotent() {
    let _lock = CWD_LOCK.lock().await;
    let _workspace = Workspace::enter();

    create_legacy_database("repeat", true, false).await;

    for _ in 0..3 {
        let pool = db::get_sqlite_pool("repeat").await.unwrap();
        let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM scrobbles")
            .fetch_one(&pool)
            .await
            .unwrap();
        assert_eq!(count, 1);
        assert_eq!(
            applied_versions(&pool).await,
            vec![20210603134630, 20210624134916, 20251027172000]
        );
        pool.close().await;
    }

    db::build_sqlite_database("repeat").await.unwrap();
    let pool = db::get_sqlite_pool("repeat").await.unwrap();
    let count: i64 = sqlx::query_scalar("SELECT COUNT(*) FROM _sqlx_migrations")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(count, 3);
    pool.close().await;
}
