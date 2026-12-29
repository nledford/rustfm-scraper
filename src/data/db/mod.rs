use std::path::Path;
use std::time::Duration;

use anyhow::Result;
use sqlx::SqlitePool;
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous};

use crate::models::saved_scrobbles::SavedScrobbles;

const FIRST_MIGRATION: &str = include_str!("../../../migrations/20210603134630_scrobbles.sql");
const SECOND_MIGRATION: &str =
    include_str!("../../../migrations/20210624134916_all_dates_view.sql");
const MBID_MIGRATION: &str =
    include_str!("../../../migrations/20251027172000_add_metabrainz_id.sql");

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

async fn apply_migrations(pool: &SqlitePool) -> Result<()> {
    let columns: Vec<(String,)> = sqlx::query_as("SELECT name FROM pragma_table_info('scrobbles')")
        .fetch_all(pool)
        .await?;

    if !columns.iter().any(|(name,)| name == "mbid") {
        sqlx::raw_sql(MBID_MIGRATION).execute(pool).await?;
    }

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

    sqlx::raw_sql(FIRST_MIGRATION).execute(&pool).await?;
    sqlx::raw_sql(SECOND_MIGRATION).execute(&pool).await?;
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

pub async fn insert_scrobbles(scrobbles: &SavedScrobbles, pool: &SqlitePool) -> Result<i32> {
    let mut tx = pool.begin().await?;
    let mut count = 0;

    for scrobble in scrobbles.get_saved_scrobbles() {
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
