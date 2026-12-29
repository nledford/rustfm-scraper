use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result};
use async_trait::async_trait;
use jiff::tz::TimeZone;
use sqlx::SqlitePool;
use sqlx::migrate::{Migrate, Migrator};
use sqlx::sqlite::{
    SqliteConnectOptions, SqliteConnection, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous,
};

use crate::application::ports::{ScrobbleStore, StorageKind};
use crate::domain::{History, Scrobble, time};

/// Migrations shipped in releases before tracking was introduced. Existing
/// databases may contain any prefix of these without a migration table, so
/// their schema is baselined instead of re-running destructive SQL.
const SCROBBLES_VERSION: i64 = 20210603134630;
const ALL_DATES_VERSION: i64 = 20210624134916;
const MBID_VERSION: i64 = 20251027172000;
const MIGRATIONS_TABLE: &str = "_sqlx_migrations";

static MIGRATOR: Migrator = sqlx::migrate!("./migrations");

/// Stores scrobbles as `<username>.db` under a data directory.
pub struct SqliteStore {
    data_dir: PathBuf,
}

impl SqliteStore {
    pub fn new(data_dir: impl Into<PathBuf>) -> Self {
        Self {
            data_dir: data_dir.into(),
        }
    }

    pub fn path(&self, username: &str) -> PathBuf {
        self.data_dir.join(format!("{username}.db"))
    }

    fn connect_options(&self, username: &str) -> SqliteConnectOptions {
        SqliteConnectOptions::new()
            .filename(self.path(username))
            .create_if_missing(true)
            .busy_timeout(Duration::from_secs(30))
            .journal_mode(SqliteJournalMode::Wal)
            .synchronous(SqliteSynchronous::Normal)
    }

    pub async fn build_database(&self, username: &str) -> Result<()> {
        if self.path(username).exists() {
            return Ok(());
        }

        let pool = SqlitePoolOptions::new()
            .max_connections(1)
            .connect_with(self.connect_options(username))
            .await?;
        apply_migrations(&pool).await?;
        pool.close().await;
        Ok(())
    }

    pub async fn pool(&self, username: &str) -> Result<SqlitePool> {
        if !self.path(username).exists() {
            self.build_database(username).await?;
        }

        let pool = SqlitePool::connect_with(self.connect_options(username)).await?;
        apply_migrations(&pool).await?;
        Ok(pool)
    }
}

#[async_trait(?Send)]
impl ScrobbleStore for SqliteStore {
    fn kind(&self) -> StorageKind {
        StorageKind::Database
    }

    async fn ensure_ready(&self, username: &str) -> Result<()> {
        self.build_database(username).await?;
        if self.path(username).exists() {
            let pool = self.pool(username).await?;
            pool.close().await;
        }
        Ok(())
    }

    async fn load(&self, username: &str) -> Result<Option<History>> {
        if !self.path(username).exists() {
            return Ok(None);
        }

        let pool = self.pool(username).await?;
        let rows: Vec<(String, String, String, bool, i64, Option<String>)> = sqlx::query_as(
            r#"
            SELECT track, artist, album, loved, timestamp_utc, mbid
            FROM scrobbles
            ORDER BY timestamp_utc DESC
            "#,
        )
        .fetch_all(&pool)
        .await?;
        pool.close().await;

        let time_zone = TimeZone::system();
        let scrobbles = rows
            .into_iter()
            .map(|(title, artist, album, loved, timestamp_utc, mbid)| {
                let local_date = time::local_date(timestamp_utc, &time_zone)
                    .context("Invalid scrobble timestamp")?;
                Ok(Scrobble {
                    title,
                    artist,
                    album,
                    loved,
                    timestamp_utc,
                    local_date,
                    mbid,
                })
            })
            .collect::<Result<Vec<Scrobble>>>()?;
        if scrobbles.is_empty() {
            return Ok(None);
        }
        Ok(Some(History::new(scrobbles)))
    }

    async fn save(&self, username: &str, history: &History) -> Result<i32> {
        let pool = self.pool(username).await?;
        let mut tx = pool.begin().await?;
        sqlx::query("DELETE FROM scrobbles")
            .execute(&mut *tx)
            .await?;
        insert_rows(&mut tx, history.as_slice()).await?;
        tx.commit().await?;
        let total = history.total_saved_scrobbles();
        pool.close().await;
        Ok(total)
    }

    async fn append(
        &self,
        username: &str,
        history: &mut History,
        new_scrobbles: &[Scrobble],
    ) -> Result<i32> {
        let mut current = self.load(username).await?.unwrap_or_default();
        current.append(new_scrobbles.iter().cloned());
        *history = current.clone();
        self.save(username, &current).await
    }

    async fn most_recent(&self, username: &str) -> Result<Option<i64>> {
        if !self.path(username).exists() {
            return Ok(None);
        }

        let pool = self.pool(username).await?;
        let most_recent: Option<(i64,)> = sqlx::query_as(
            r#"
            SELECT timestamp_utc
            FROM scrobbles
            ORDER BY timestamp_utc DESC
            LIMIT 1
            "#,
        )
        .fetch_optional(&pool)
        .await?;
        pool.close().await;
        Ok(most_recent.map(|(timestamp,)| timestamp))
    }
}

async fn insert_rows(
    tx: &mut sqlx::Transaction<'_, sqlx::Sqlite>,
    scrobbles: &[Scrobble],
) -> Result<()> {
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
        .execute(&mut **tx)
        .await?;
    }
    Ok(())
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

pub fn database_path(data_dir: &Path, username: &str) -> PathBuf {
    data_dir.join(format!("{username}.db"))
}
