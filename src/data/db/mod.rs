use std::path::Path;
use std::time::Duration;

use anyhow::Result;
use sqlx::SqlitePool;
use sqlx::migrate::{Migrate, Migrator};
use sqlx::sqlite::{
    SqliteConnectOptions, SqliteConnection, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous,
};

use crate::domain::History;

/// Migrations shipped in releases before tracking was introduced. Existing
/// databases may contain any prefix of these without a migration table, so
/// their schema is baselined instead of re-running destructive SQL.
const SCROBBLES_VERSION: i64 = 20210603134630;
const ALL_DATES_VERSION: i64 = 20210624134916;
const MBID_VERSION: i64 = 20251027172000;
const MIGRATIONS_TABLE: &str = "_sqlx_migrations";

static MIGRATOR: Migrator = sqlx::migrate!("./migrations");

fn database_name(username: &str) -> String {
    format!("{}.db", username)
}

fn check_if_sqlite_database_exists(username: &str) -> bool {
    Path::new(&database_name(username)).exists()
}

fn connect_options(database_name: &str) -> SqliteConnectOptions {
    SqliteConnectOptions::new()
        .filename(database_name)
        .busy_timeout(Duration::from_secs(30))
        .journal_mode(SqliteJournalMode::Wal)
        .synchronous(SqliteSynchronous::Normal)
}

async fn schema_object_exists(
    conn: &mut SqliteConnection,
    object_type: &str,
    name: &str,
) -> Result<bool> {
    let count: i64 =
        sqlx::query_scalar("SELECT COUNT(*) FROM sqlite_master WHERE type = ?1 AND name = ?2")
            .bind(object_type)
            .bind(name)
            .fetch_one(&mut *conn)
            .await?;

    Ok(count > 0)
}

async fn has_mbid_column(conn: &mut SqliteConnection) -> Result<bool> {
    let count: i64 = sqlx::query_scalar(
        "SELECT COUNT(*) FROM pragma_table_info('scrobbles') WHERE name = 'mbid'",
    )
    .fetch_one(&mut *conn)
    .await?;

    Ok(count > 0)
}

async fn baseline_legacy_database(conn: &mut SqliteConnection, migrator: &Migrator) -> Result<()> {
    if schema_object_exists(&mut *conn, "table", MIGRATIONS_TABLE).await? {
        return Ok(());
    }

    // A fresh database has no scrobbles table yet; let every migration run in
    // order and create the tracking table itself.
    if !schema_object_exists(&mut *conn, "table", "scrobbles").await? {
        return Ok(());
    }

    conn.ensure_migrations_table(MIGRATIONS_TABLE).await?;

    let has_all_dates = schema_object_exists(&mut *conn, "table", "all_dates_tbl").await?
        && schema_object_exists(&mut *conn, "view", "all_dates").await?;
    let has_mbid = has_mbid_column(&mut *conn).await?;

    for migration in migrator.iter() {
        let already_applied = match migration.version {
            SCROBBLES_VERSION => true,
            ALL_DATES_VERSION => has_all_dates,
            MBID_VERSION => has_mbid,
            _ => false,
        };

        if already_applied {
            conn.skip(MIGRATIONS_TABLE, migration).await?;
        }
    }

    Ok(())
}

async fn apply_migrations(pool: &SqlitePool) -> Result<()> {
    let mut conn = pool.acquire().await?;
    baseline_legacy_database(&mut conn, &MIGRATOR).await?;
    MIGRATOR.run(&mut *conn).await?;

    Ok(())
}

pub async fn build_sqlite_database(username: &str) -> Result<()> {
    if check_if_sqlite_database_exists(username) {
        return Ok(());
    }

    let db_name = database_name(username);
    let options = connect_options(&db_name).create_if_missing(true);
    let pool = SqlitePoolOptions::new()
        .max_connections(1)
        .connect_with(options)
        .await?;

    apply_migrations(&pool).await?;

    pool.close().await;

    Ok(())
}

pub async fn get_sqlite_pool(username: &str) -> Result<SqlitePool> {
    if !check_if_sqlite_database_exists(username) {
        build_sqlite_database(username).await?;
    }

    let db_name = database_name(username);
    let options = connect_options(&db_name).create_if_missing(true);
    let pool = SqlitePool::connect_with(options).await?;
    apply_migrations(&pool).await?;

    Ok(pool)
}

pub async fn insert_scrobbles(scrobbles: &History, pool: &SqlitePool) -> Result<i32> {
    let mut tx = pool.begin().await?;
    let mut count = 0;

    for scrobble in scrobbles {
        sqlx::query(
            r#"
            INSERT INTO scrobbles (track, artist, album, loved, timestamp_utc, mbid)
            VALUES (?1, ?2, ?3, ?4, ?5, ?6)
            "#,
        )
        .bind(&scrobble.title)
        .bind(&scrobble.artist)
        .bind(&scrobble.album)
        .bind(scrobble.loved)
        .bind(scrobble.timestamp_utc)
        .bind(&scrobble.mbid)
        .execute(&mut *tx)
        .await?;
        count += 1;
    }

    tx.commit().await?;

    Ok(count)
}

pub async fn get_most_recent_scrobble(pool: &SqlitePool) -> Result<i64> {
    let most_recent_scrobble: Option<(i64,)> = sqlx::query_as(
        r#"
        SELECT timestamp_utc
        FROM scrobbles
        ORDER BY timestamp_utc DESC
        LIMIT 1
        "#,
    )
    .fetch_optional(pool)
    .await?;

    let most_recent_scrobble = most_recent_scrobble.map_or(0, |(timestamp,)| timestamp + 10);

    Ok(most_recent_scrobble)
}
