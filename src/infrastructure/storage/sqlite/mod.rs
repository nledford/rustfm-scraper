//! SQLite adapter for history, catalog, fetch runs, and export ledger state.
//!
//! Connection setup and migrations live here; catalog helpers and export
//! queries are split into sibling modules to keep the SQL surface reviewable.
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result};
use async_trait::async_trait;
use sqlx::SqlitePool;
use sqlx::migrate::Migrator;
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous};
use tokio::sync::Mutex;

use crate::application::ports::{
    AccountMismatch, AppendResult, FetchRunFinish, FetchRunStart, ScrobbleStore, StorageKind,
};
use crate::domain::{History, Scrobble, ScrobbleSeed, UserProfile};
use crate::infrastructure::fs;

// Catalog resolution/merge helpers.
mod catalog;
// Export source and ledger implementations.
mod export;

use catalog::insert_scrobbles;

static MIGRATOR: Migrator = sqlx::migrate!("./migrations");
const DATABASE_FILE_NAME: &str = "rustfm-scraper.db";

/// Stores the single account's history in a normalized SQLite schema.
pub struct SqliteStore {
    path: PathBuf,
    pool: Mutex<Option<SqlitePool>>,
}

impl SqliteStore {
    /// Open the default database file under `data_dir`.
    ///
    /// # Examples
    ///
    /// ```
    /// let store = rustfm_scraper::infrastructure::storage::SqliteStore::new("/tmp/rustfm-example");
    /// assert!(store.path().ends_with("rustfm-scraper.db"));
    /// ```
    pub fn new(data_dir: impl Into<PathBuf>) -> Self {
        Self::from_path(data_dir.into().join(DATABASE_FILE_NAME))
    }

    /// Open (or lazily create) a database at an explicit path.
    ///
    /// # Examples
    ///
    /// ```
    /// let store = rustfm_scraper::infrastructure::storage::SqliteStore::from_path("/tmp/example.db");
    /// assert_eq!(store.path(), std::path::Path::new("/tmp/example.db"));
    /// ```
    pub fn from_path(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            pool: Mutex::new(None),
        }
    }

    /// Return the database file path without opening the pool.
    pub fn path(&self) -> &Path {
        &self.path
    }

    fn connect_options(&self) -> SqliteConnectOptions {
        SqliteConnectOptions::new()
            .filename(&self.path)
            .create_if_missing(true)
            .foreign_keys(true)
            .busy_timeout(Duration::from_secs(30))
            .journal_mode(SqliteJournalMode::Wal)
            .synchronous(SqliteSynchronous::Normal)
    }

    /// Return the connection pool, opening the database and applying
    /// migrations on first use.
    pub async fn pool(&self) -> Result<SqlitePool> {
        let mut guard = self.pool.lock().await;
        if let Some(pool) = guard.as_ref() {
            return Ok(pool.clone());
        }
        if let Some(parent) = self.path.parent() {
            fs::ensure_private_dir(parent)?;
        }
        let pool = SqlitePoolOptions::new()
            .max_connections(5)
            .connect_with(self.connect_options())
            .await
            .context("Error opening SQLite database")?;
        MIGRATOR
            .run(&pool)
            .await
            .context("Error applying SQLite migrations")?;
        if self.path.exists() {
            fs::set_private_file_permissions(&self.path)?;
        }
        *guard = Some(pool.clone());
        Ok(pool)
    }

    /// Close the pool if it is open, allowing filesystem cleanup on Windows.
    pub async fn close(&self) -> Result<()> {
        let pool = self.pool.lock().await.take();
        if let Some(pool) = pool {
            pool.close().await;
        }
        Ok(())
    }
}

#[async_trait(?Send)]
impl ScrobbleStore for SqliteStore {
    fn kind(&self) -> StorageKind {
        StorageKind::Database
    }

    async fn ensure_ready(&self) -> Result<()> {
        self.pool().await?;
        Ok(())
    }

    async fn reconcile_profile(&self, profile: &UserProfile, observed_at: i64) -> Result<()> {
        let pool = self.pool().await?;
        let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
        let existing: Option<(Option<String>, String)> =
            sqlx::query_as("SELECT lastfm_id, username FROM profile WHERE id = 1")
                .fetch_optional(&mut *tx)
                .await?;

        match existing {
            None => {
                sqlx::query(
                    "INSERT INTO profile (id, lastfm_id, username, profile_url, registered_at, last_play_count, profile_fetched_at, updated_at)
                     VALUES (1, ?1, ?2, ?3, ?4, ?5, ?6, ?6)",
                )
                .bind(profile.lastfm_id.as_deref())
                .bind(&profile.name)
                .bind(profile.profile_url.as_deref())
                .bind(profile.registered_at)
                .bind(profile.play_count)
                .bind(observed_at)
                .execute(&mut *tx)
                .await?;
            }
            Some((stored_id, stored_username)) => {
                let mismatch = match (stored_id.as_deref(), profile.lastfm_id.as_deref()) {
                    (Some(stored), Some(fetched)) => stored != fetched,
                    (Some(_), None) => true,
                    (None, _) => stored_username != profile.name,
                };
                if mismatch {
                    return Err(AccountMismatch {
                        stored: stored_id,
                        fetched: profile.lastfm_id.clone(),
                    }
                    .into());
                }
                sqlx::query(
                    "UPDATE profile
                     SET lastfm_id = COALESCE(?1, lastfm_id),
                         username = ?2,
                         profile_url = ?3,
                         registered_at = COALESCE(?4, registered_at),
                         last_play_count = ?5,
                         profile_fetched_at = ?6,
                         updated_at = ?6
                     WHERE id = 1",
                )
                .bind(profile.lastfm_id.as_deref())
                .bind(&profile.name)
                .bind(profile.profile_url.as_deref())
                .bind(profile.registered_at)
                .bind(profile.play_count)
                .bind(observed_at)
                .execute(&mut *tx)
                .await?;
            }
        }
        tx.commit().await?;
        Ok(())
    }

    async fn load(&self) -> Result<Option<History>> {
        let pool = self.pool().await?;
        let rows: Vec<(
            i64,
            String,
            i64,
            String,
            Option<String>,
            Option<String>,
            Option<String>,
            Option<String>,
            Option<String>,
            String,
            Option<String>,
            Option<String>,
            Option<i64>,
            Option<i64>,
        )> = sqlx::query_as(
            "SELECT s.scrobbled_at, s.source, s.fetched_at,
                    a.name, a.mbid, a.url,
                    al.title, al.mbid, al.url,
                    t.title, t.mbid, t.url, t.loved, t.loved_observed_at
             FROM scrobbles s
             JOIN tracks t ON t.id = s.track_id
             JOIN artists a ON a.id = t.artist_id
             LEFT JOIN albums al ON al.id = t.album_id
             ORDER BY s.scrobbled_at DESC, s.id DESC",
        )
        .fetch_all(&pool)
        .await?;

        let mut scrobbles = Vec::with_capacity(rows.len());
        for (
            scrobbled_at,
            source,
            fetched_at,
            artist_name,
            artist_mbid,
            artist_url,
            album_title,
            album_mbid,
            album_url,
            title,
            track_mbid,
            track_url,
            loved,
            loved_observed_at,
        ) in rows
        {
            scrobbles.push(Scrobble::new(ScrobbleSeed {
                title,
                artist: artist_name,
                album: album_title,
                track_mbid,
                artist_mbid,
                album_mbid,
                track_url,
                artist_url,
                album_url,
                loved: loved.map(|value| value != 0),
                loved_observed_at,
                timestamp_utc: scrobbled_at,
                source,
                fetched_at_utc: fetched_at,
            })?);
        }
        if scrobbles.is_empty() {
            Ok(None)
        } else {
            Ok(Some(History::new(scrobbles)))
        }
    }

    async fn save(&self, history: &History, fetch_id: Option<i64>) -> Result<i32> {
        let pool = self.pool().await?;
        let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
        sqlx::query("DELETE FROM scrobbles")
            .execute(&mut *tx)
            .await?;
        insert_scrobbles(&mut tx, history.as_slice(), fetch_id).await?;
        let (total,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM scrobbles")
            .fetch_one(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(total as i32)
    }

    async fn append(
        &self,
        new_scrobbles: &[Scrobble],
        fetch_id: Option<i64>,
    ) -> Result<AppendResult> {
        let pool = self.pool().await?;
        let mut tx = pool.begin_with("BEGIN IMMEDIATE").await?;
        let added = insert_scrobbles(&mut tx, new_scrobbles, fetch_id).await?;
        let (total,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM scrobbles")
            .fetch_one(&mut *tx)
            .await?;
        tx.commit().await?;
        Ok(AppendResult {
            added,
            total: total as i32,
        })
    }

    async fn most_recent(&self) -> Result<Option<i64>> {
        let pool = self.pool().await?;
        let row: Option<(i64,)> =
            sqlx::query_as("SELECT scrobbled_at FROM scrobbles ORDER BY scrobbled_at DESC LIMIT 1")
                .fetch_optional(&pool)
                .await?;
        Ok(row.map(|(value,)| value))
    }

    async fn begin_fetch_run(&self, start: &FetchRunStart) -> Result<i64> {
        let pool = self.pool().await?;
        let result = sqlx::query(
            "INSERT INTO fetch_runs
                (source, started_at, status, requested_from, requested_to, page_size, expected_play_count, app_version)
             VALUES (?1, ?2, 'running', ?3, ?4, ?5, ?6, ?7)",
        )
        .bind(&start.source)
        .bind(start.started_at)
        .bind(start.requested_from)
        .bind(start.requested_to)
        .bind(start.page_size)
        .bind(start.expected_play_count)
        .bind(start.app_version.as_deref())
        .execute(&pool)
        .await?;
        Ok(result.last_insert_rowid())
    }

    async fn finish_fetch_run(&self, run_id: i64, finish: &FetchRunFinish) -> Result<()> {
        if run_id == 0 {
            return Ok(());
        }
        let pool = self.pool().await?;
        sqlx::query(
            "UPDATE fetch_runs
             SET finished_at = ?1, status = ?2, pages_fetched = ?3,
                 reported_total = ?4, reported_total_pages = ?5,
                 tracks_seen = ?6, tracks_added = ?7, error_code = ?8
             WHERE id = ?9",
        )
        .bind(finish.finished_at)
        .bind(finish.status.as_str())
        .bind(finish.pages_fetched as i64)
        .bind(finish.reported_total)
        .bind(finish.reported_total_pages)
        .bind(finish.tracks_seen as i64)
        .bind(finish.tracks_added as i64)
        .bind(finish.error_code.as_deref())
        .bind(run_id)
        .execute(&pool)
        .await?;
        Ok(())
    }
}
