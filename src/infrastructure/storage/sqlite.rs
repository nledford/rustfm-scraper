use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{Context, Result};
use async_trait::async_trait;
use sqlx::SqlitePool;
use sqlx::migrate::Migrator;
use sqlx::sqlite::{SqliteConnectOptions, SqliteJournalMode, SqlitePoolOptions, SqliteSynchronous};
use sqlx::{Sqlite, Transaction};
use tokio::sync::Mutex;

use crate::application::export::{
    ExportCursor, ExportFilter, ExportItem, ExportPage, PortableListen,
};
use crate::application::ports::{
    AccountMismatch, AppendResult, ExportHistorySource, ExportLedger, ExportRunFinish,
    ExportRunStart, FetchRunFinish, FetchRunStart, ScrobbleStore, StorageKind,
};
use crate::domain::{History, Scrobble, ScrobbleSeed, UserProfile, text_key};
use crate::infrastructure::fs;

static MIGRATOR: Migrator = sqlx::migrate!("./migrations");
const DATABASE_FILE_NAME: &str = "rustfm-scraper.db";

/// Stores the single account's history in a normalized SQLite schema.
pub struct SqliteStore {
    path: PathBuf,
    pool: Mutex<Option<SqlitePool>>,
}

impl SqliteStore {
    pub fn new(data_dir: impl Into<PathBuf>) -> Self {
        Self::from_path(data_dir.into().join(DATABASE_FILE_NAME))
    }

    pub fn from_path(path: impl Into<PathBuf>) -> Self {
        Self {
            path: path.into(),
            pool: Mutex::new(None),
        }
    }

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

async fn insert_scrobbles(
    tx: &mut Transaction<'_, Sqlite>,
    scrobbles: &[Scrobble],
    fetch_id: Option<i64>,
) -> Result<usize> {
    let mut added = 0;
    for scrobble in scrobbles {
        let observed_at = scrobble.fetched_at_utc();
        let artist_id = resolve_artist(tx, scrobble, observed_at).await?;
        let album_id = resolve_album(tx, artist_id, scrobble, observed_at).await?;
        let track_id = resolve_track(tx, artist_id, album_id, scrobble, observed_at).await?;
        let result = sqlx::query(
            "INSERT INTO scrobbles (track_id, scrobbled_at, source, fetch_id, fetched_at)
             VALUES (?1, ?2, ?3, ?4, ?5)
             ON CONFLICT (track_id, scrobbled_at) DO NOTHING",
        )
        .bind(track_id)
        .bind(scrobble.timestamp_utc())
        .bind(scrobble.source())
        .bind(fetch_id)
        .bind(scrobble.fetched_at_utc())
        .execute(&mut **tx)
        .await?;
        added += result.rows_affected() as usize;
    }
    Ok(added)
}

async fn resolve_artist(
    tx: &mut Transaction<'_, Sqlite>,
    scrobble: &Scrobble,
    observed_at: i64,
) -> Result<i64> {
    let mbid = scrobble.artist_mbid();
    let name_key = scrobble.artist_key();

    if let Some(mbid) = mbid {
        let by_mbid: Option<(i64,)> = sqlx::query_as("SELECT id FROM artists WHERE mbid = ?1")
            .bind(mbid)
            .fetch_optional(&mut **tx)
            .await?;
        if let Some((id,)) = by_mbid {
            let fallback: Option<(i64,)> = sqlx::query_as(
                "SELECT id FROM artists WHERE mbid IS NULL AND name_key = ?1 AND id <> ?2 LIMIT 1",
            )
            .bind(&name_key)
            .bind(id)
            .fetch_optional(&mut **tx)
            .await?;
            if let Some((fallback_id,)) = fallback {
                merge_artist(tx, fallback_id, id, observed_at).await?;
            }
            sqlx::query(
                "UPDATE artists SET name = ?1, name_key = ?2,
                    url = COALESCE(?3, url), updated_at = ?4 WHERE id = ?5",
            )
            .bind(scrobble.artist())
            .bind(&name_key)
            .bind(scrobble.artist_url())
            .bind(observed_at)
            .bind(id)
            .execute(&mut **tx)
            .await?;
            return Ok(id);
        }
        let fallback: Option<(i64,)> =
            sqlx::query_as("SELECT id FROM artists WHERE mbid IS NULL AND name_key = ?1 LIMIT 1")
                .bind(&name_key)
                .fetch_optional(&mut **tx)
                .await?;
        if let Some((id,)) = fallback {
            sqlx::query(
                "UPDATE artists SET mbid = ?1, name = ?2, name_key = ?3,
                    url = COALESCE(?4, url), updated_at = ?5 WHERE id = ?6",
            )
            .bind(mbid)
            .bind(scrobble.artist())
            .bind(&name_key)
            .bind(scrobble.artist_url())
            .bind(observed_at)
            .bind(id)
            .execute(&mut **tx)
            .await?;
            return Ok(id);
        }
        let result = sqlx::query(
            "INSERT INTO artists (mbid, name, name_key, url, first_seen_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?5)",
        )
        .bind(mbid)
        .bind(scrobble.artist())
        .bind(&name_key)
        .bind(scrobble.artist_url())
        .bind(observed_at)
        .execute(&mut **tx)
        .await?;
        return Ok(result.last_insert_rowid());
    }

    let fallback: Option<(i64,)> =
        sqlx::query_as("SELECT id FROM artists WHERE mbid IS NULL AND name_key = ?1 LIMIT 1")
            .bind(&name_key)
            .fetch_optional(&mut **tx)
            .await?;
    if let Some((id,)) = fallback {
        sqlx::query(
            "UPDATE artists SET name = ?1, name_key = ?2,
                url = COALESCE(?3, url), updated_at = ?4 WHERE id = ?5",
        )
        .bind(scrobble.artist())
        .bind(&name_key)
        .bind(scrobble.artist_url())
        .bind(observed_at)
        .bind(id)
        .execute(&mut **tx)
        .await?;
        return Ok(id);
    }
    let result = sqlx::query(
        "INSERT INTO artists (mbid, name, name_key, url, first_seen_at, updated_at)
         VALUES (NULL, ?1, ?2, ?3, ?4, ?4)",
    )
    .bind(scrobble.artist())
    .bind(&name_key)
    .bind(scrobble.artist_url())
    .bind(observed_at)
    .execute(&mut **tx)
    .await?;
    Ok(result.last_insert_rowid())
}

async fn resolve_album(
    tx: &mut Transaction<'_, Sqlite>,
    artist_id: i64,
    scrobble: &Scrobble,
    observed_at: i64,
) -> Result<Option<i64>> {
    let Some(title) = scrobble.album() else {
        return Ok(None);
    };
    let title_key = scrobble.album_key().unwrap_or_else(|| text_key(title));
    let mbid = scrobble.album_mbid();

    if let Some(mbid) = mbid {
        let by_mbid: Option<(i64,)> = sqlx::query_as("SELECT id FROM albums WHERE mbid = ?1")
            .bind(mbid)
            .fetch_optional(&mut **tx)
            .await?;
        if let Some((id,)) = by_mbid {
            let fallback: Option<(i64,)> = sqlx::query_as(
                "SELECT id FROM albums WHERE mbid IS NULL AND artist_id = ?1 AND title_key = ?2 AND id <> ?3 LIMIT 1",
            )
            .bind(artist_id)
            .bind(&title_key)
            .bind(id)
            .fetch_optional(&mut **tx)
            .await?;
            if let Some((fallback_id,)) = fallback {
                merge_album(tx, fallback_id, id, observed_at).await?;
            }
            sqlx::query(
                "UPDATE albums SET title = ?1, title_key = ?2,
                    url = COALESCE(?3, url), updated_at = ?4 WHERE id = ?5",
            )
            .bind(title)
            .bind(&title_key)
            .bind(scrobble.album_url())
            .bind(observed_at)
            .bind(id)
            .execute(&mut **tx)
            .await?;
            return Ok(Some(id));
        }
        let fallback: Option<(i64,)> = sqlx::query_as(
            "SELECT id FROM albums WHERE mbid IS NULL AND artist_id = ?1 AND title_key = ?2 LIMIT 1",
        )
        .bind(artist_id)
        .bind(&title_key)
        .fetch_optional(&mut **tx)
        .await?;
        if let Some((id,)) = fallback {
            sqlx::query(
                "UPDATE albums SET mbid = ?1, title = ?2, title_key = ?3,
                    url = COALESCE(?4, url), updated_at = ?5 WHERE id = ?6",
            )
            .bind(mbid)
            .bind(title)
            .bind(&title_key)
            .bind(scrobble.album_url())
            .bind(observed_at)
            .bind(id)
            .execute(&mut **tx)
            .await?;
            return Ok(Some(id));
        }
        let result = sqlx::query(
            "INSERT INTO albums (artist_id, mbid, title, title_key, url, first_seen_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?6)",
        )
        .bind(artist_id)
        .bind(mbid)
        .bind(title)
        .bind(&title_key)
        .bind(scrobble.album_url())
        .bind(observed_at)
        .execute(&mut **tx)
        .await?;
        return Ok(Some(result.last_insert_rowid()));
    }

    let fallback: Option<(i64,)> = sqlx::query_as(
        "SELECT id FROM albums WHERE mbid IS NULL AND artist_id = ?1 AND title_key = ?2 LIMIT 1",
    )
    .bind(artist_id)
    .bind(&title_key)
    .fetch_optional(&mut **tx)
    .await?;
    if let Some((id,)) = fallback {
        sqlx::query(
            "UPDATE albums SET title = ?1, title_key = ?2,
                url = COALESCE(?3, url), updated_at = ?4 WHERE id = ?5",
        )
        .bind(title)
        .bind(&title_key)
        .bind(scrobble.album_url())
        .bind(observed_at)
        .bind(id)
        .execute(&mut **tx)
        .await?;
        return Ok(Some(id));
    }
    let result = sqlx::query(
        "INSERT INTO albums (artist_id, mbid, title, title_key, url, first_seen_at, updated_at)
         VALUES (?1, NULL, ?2, ?3, ?4, ?5, ?5)",
    )
    .bind(artist_id)
    .bind(title)
    .bind(&title_key)
    .bind(scrobble.album_url())
    .bind(observed_at)
    .execute(&mut **tx)
    .await?;
    Ok(Some(result.last_insert_rowid()))
}

async fn resolve_track(
    tx: &mut Transaction<'_, Sqlite>,
    artist_id: i64,
    album_id: Option<i64>,
    scrobble: &Scrobble,
    observed_at: i64,
) -> Result<i64> {
    let title_key = scrobble.title_key();
    let loved = scrobble.loved().map(i64::from);
    let loved_observed_at = scrobble.loved_observed_at();
    let mbid = scrobble.track_mbid();

    if let Some(mbid) = mbid {
        let by_mbid: Option<(i64,)> = sqlx::query_as("SELECT id FROM tracks WHERE mbid = ?1")
            .bind(mbid)
            .fetch_optional(&mut **tx)
            .await?;
        if let Some((id,)) = by_mbid {
            let fallback =
                find_mbidless_track_for_mbid(tx, artist_id, album_id, &title_key, Some(id)).await?;
            if let Some(fallback_id) = fallback {
                merge_track(tx, fallback_id, id, observed_at).await?;
            }
            sqlx::query(
                "UPDATE tracks SET artist_id = ?1, album_id = COALESCE(?2, album_id),
                    title = ?3, title_key = ?4, url = COALESCE(?5, url),
                    loved = COALESCE(?6, loved), loved_observed_at = COALESCE(?7, loved_observed_at),
                    updated_at = ?8 WHERE id = ?9",
            )
            .bind(artist_id)
            .bind(album_id)
            .bind(scrobble.title())
            .bind(&title_key)
            .bind(scrobble.track_url())
            .bind(loved)
            .bind(loved_observed_at)
            .bind(observed_at)
            .bind(id)
            .execute(&mut **tx)
            .await?;
            return Ok(id);
        }
        let fallback =
            find_mbidless_track_for_mbid(tx, artist_id, album_id, &title_key, None).await?;
        if let Some(id) = fallback {
            sqlx::query(
                "UPDATE tracks SET mbid = ?1, artist_id = ?2, album_id = ?3,
                    title = ?4, title_key = ?5, url = COALESCE(?6, url),
                    loved = COALESCE(?7, loved), loved_observed_at = COALESCE(?8, loved_observed_at),
                    updated_at = ?9 WHERE id = ?10",
            )
            .bind(mbid)
            .bind(artist_id)
            .bind(album_id)
            .bind(scrobble.title())
            .bind(&title_key)
            .bind(scrobble.track_url())
            .bind(loved)
            .bind(loved_observed_at)
            .bind(observed_at)
            .bind(id)
            .execute(&mut **tx)
            .await?;
            return Ok(id);
        }
        let result = sqlx::query(
            "INSERT INTO tracks
                (artist_id, album_id, mbid, title, title_key, url, loved, loved_observed_at, first_seen_at, updated_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?9)",
        )
        .bind(artist_id)
        .bind(album_id)
        .bind(mbid)
        .bind(scrobble.title())
        .bind(&title_key)
        .bind(scrobble.track_url())
        .bind(loved)
        .bind(loved_observed_at)
        .bind(observed_at)
        .execute(&mut **tx)
        .await?;
        return Ok(result.last_insert_rowid());
    }

    let fallback = find_mbidless_track(tx, artist_id, album_id, &title_key, None).await?;
    if let Some(id) = fallback {
        sqlx::query(
            "UPDATE tracks SET artist_id = ?1, album_id = COALESCE(?2, album_id),
                title = ?3, title_key = ?4, url = COALESCE(?5, url),
                loved = COALESCE(?6, loved), loved_observed_at = COALESCE(?7, loved_observed_at),
                updated_at = ?8 WHERE id = ?9",
        )
        .bind(artist_id)
        .bind(album_id)
        .bind(scrobble.title())
        .bind(&title_key)
        .bind(scrobble.track_url())
        .bind(loved)
        .bind(loved_observed_at)
        .bind(observed_at)
        .bind(id)
        .execute(&mut **tx)
        .await?;
        return Ok(id);
    }
    if album_id.is_some() {
        let null_album: Option<(i64,)> = sqlx::query_as(
            "SELECT id FROM tracks WHERE mbid IS NULL AND artist_id = ?1 AND album_id IS NULL AND title_key = ?2 LIMIT 1",
        )
        .bind(artist_id)
        .bind(&title_key)
        .fetch_optional(&mut **tx)
        .await?;
        if let Some((id,)) = null_album {
            sqlx::query(
                "UPDATE tracks SET album_id = ?1, title = ?2, title_key = ?3,
                    url = COALESCE(?4, url), loved = COALESCE(?5, loved),
                    loved_observed_at = COALESCE(?6, loved_observed_at), updated_at = ?7
                 WHERE id = ?8",
            )
            .bind(album_id)
            .bind(scrobble.title())
            .bind(&title_key)
            .bind(scrobble.track_url())
            .bind(loved)
            .bind(loved_observed_at)
            .bind(observed_at)
            .bind(id)
            .execute(&mut **tx)
            .await?;
            return Ok(id);
        }
    }
    let result = sqlx::query(
        "INSERT INTO tracks
            (artist_id, album_id, mbid, title, title_key, url, loved, loved_observed_at, first_seen_at, updated_at)
         VALUES (?1, ?2, NULL, ?3, ?4, ?5, ?6, ?7, ?8, ?8)",
    )
    .bind(artist_id)
    .bind(album_id)
    .bind(scrobble.title())
    .bind(&title_key)
    .bind(scrobble.track_url())
    .bind(loved)
    .bind(loved_observed_at)
    .bind(observed_at)
    .execute(&mut **tx)
    .await?;
    Ok(result.last_insert_rowid())
}

async fn find_mbidless_track_for_mbid(
    tx: &mut Transaction<'_, Sqlite>,
    artist_id: i64,
    album_id: Option<i64>,
    title_key: &str,
    exclude: Option<i64>,
) -> Result<Option<i64>> {
    if let Some(id) = find_mbidless_track(tx, artist_id, album_id, title_key, exclude).await? {
        return Ok(Some(id));
    }
    if album_id.is_some() {
        let row: Option<(i64,)> = sqlx::query_as(
            "SELECT id FROM tracks
             WHERE mbid IS NULL AND artist_id = ?1 AND album_id IS NULL AND title_key = ?2
               AND (?3 IS NULL OR id <> ?3)
             LIMIT 1",
        )
        .bind(artist_id)
        .bind(title_key)
        .bind(exclude)
        .fetch_optional(&mut **tx)
        .await?;
        return Ok(row.map(|(id,)| id));
    }
    Ok(None)
}

async fn find_mbidless_track(
    tx: &mut Transaction<'_, Sqlite>,
    artist_id: i64,
    album_id: Option<i64>,
    title_key: &str,
    exclude: Option<i64>,
) -> Result<Option<i64>> {
    let row: Option<(i64,)> = if let Some(album_id) = album_id {
        sqlx::query_as(
            "SELECT id FROM tracks
             WHERE mbid IS NULL AND artist_id = ?1 AND album_id = ?2 AND title_key = ?3
               AND (?4 IS NULL OR id <> ?4)
             LIMIT 1",
        )
        .bind(artist_id)
        .bind(album_id)
        .bind(title_key)
        .bind(exclude)
        .fetch_optional(&mut **tx)
        .await?
    } else {
        sqlx::query_as(
            "SELECT id FROM tracks
             WHERE mbid IS NULL AND artist_id = ?1 AND album_id IS NULL AND title_key = ?2
               AND (?3 IS NULL OR id <> ?3)
             LIMIT 1",
        )
        .bind(artist_id)
        .bind(title_key)
        .bind(exclude)
        .fetch_optional(&mut **tx)
        .await?
    };
    Ok(row.map(|(id,)| id))
}

async fn move_export_items(
    tx: &mut Transaction<'_, Sqlite>,
    from_scrobble_id: i64,
    to_scrobble_id: i64,
) -> Result<()> {
    sqlx::query(
        "INSERT INTO export_items
            (destination, destination_account, source_scrobble_id, status, remote_key,
             payload_version, attempts, last_error_code, last_run_id, updated_at, sent_at)
         SELECT destination, destination_account, ?1, status, remote_key,
                payload_version, attempts, last_error_code, last_run_id, updated_at, sent_at
         FROM export_items
         WHERE source_scrobble_id = ?2
         ON CONFLICT (destination, destination_account, source_scrobble_id) DO UPDATE SET
             status = CASE
                 WHEN export_items.status = 'sent' OR excluded.status = 'sent' THEN 'sent'
                 ELSE excluded.status
             END,
             remote_key = COALESCE(export_items.remote_key, excluded.remote_key),
             payload_version = MAX(export_items.payload_version, excluded.payload_version),
             attempts = MAX(export_items.attempts, excluded.attempts),
             last_error_code = CASE
                 WHEN export_items.status = 'sent' OR excluded.status = 'sent' THEN NULL
                 ELSE excluded.last_error_code
             END,
             last_run_id = COALESCE(excluded.last_run_id, export_items.last_run_id),
             updated_at = MAX(export_items.updated_at, excluded.updated_at),
             sent_at = COALESCE(export_items.sent_at, excluded.sent_at)",
    )
    .bind(to_scrobble_id)
    .bind(from_scrobble_id)
    .execute(&mut **tx)
    .await?;
    sqlx::query("DELETE FROM export_items WHERE source_scrobble_id = ?1")
        .bind(from_scrobble_id)
        .execute(&mut **tx)
        .await?;
    Ok(())
}

async fn merge_track(
    tx: &mut Transaction<'_, Sqlite>,
    from_id: i64,
    to_id: i64,
    now: i64,
) -> Result<()> {
    let rows: Vec<(i64, i64, String, Option<i64>, i64)> = sqlx::query_as(
        "SELECT id, scrobbled_at, source, fetch_id, fetched_at
         FROM scrobbles WHERE track_id = ?1 ORDER BY fetched_at, id",
    )
    .bind(from_id)
    .fetch_all(&mut **tx)
    .await?;
    let mut collapsed = 0_u64;
    for (scrobble_id, scrobbled_at, _source, _fetch_id, fetched_at) in rows {
        let target: Option<(i64, i64)> = sqlx::query_as(
            "SELECT id, fetched_at FROM scrobbles WHERE track_id = ?1 AND scrobbled_at = ?2",
        )
        .bind(to_id)
        .bind(scrobbled_at)
        .fetch_optional(&mut **tx)
        .await?;
        if let Some((target_id, target_fetched_at)) = target {
            if (fetched_at, scrobble_id) < (target_fetched_at, target_id) {
                move_export_items(tx, target_id, scrobble_id).await?;
                sqlx::query("DELETE FROM scrobbles WHERE id = ?1")
                    .bind(target_id)
                    .execute(&mut **tx)
                    .await?;
                sqlx::query("UPDATE scrobbles SET track_id = ?1 WHERE id = ?2")
                    .bind(to_id)
                    .bind(scrobble_id)
                    .execute(&mut **tx)
                    .await?;
            } else {
                move_export_items(tx, scrobble_id, target_id).await?;
                sqlx::query("DELETE FROM scrobbles WHERE id = ?1")
                    .bind(scrobble_id)
                    .execute(&mut **tx)
                    .await?;
            }
            collapsed += 1;
        } else {
            sqlx::query("UPDATE scrobbles SET track_id = ?1 WHERE id = ?2")
                .bind(to_id)
                .bind(scrobble_id)
                .execute(&mut **tx)
                .await?;
        }
    }
    sqlx::query("DELETE FROM tracks WHERE id = ?1")
        .bind(from_id)
        .execute(&mut **tx)
        .await?;
    record_merge(
        tx,
        "track",
        from_id,
        to_id,
        "catalog identity merge",
        Some(collapsed as i64),
        now,
    )
    .await
}

async fn merge_album(
    tx: &mut Transaction<'_, Sqlite>,
    from_id: i64,
    to_id: i64,
    now: i64,
) -> Result<()> {
    let target_artist_id: (i64,) = sqlx::query_as("SELECT artist_id FROM albums WHERE id = ?1")
        .bind(to_id)
        .fetch_one(&mut **tx)
        .await?;
    let tracks: Vec<(i64, Option<String>, i64, String)> =
        sqlx::query_as("SELECT id, mbid, artist_id, title_key FROM tracks WHERE album_id = ?1")
            .bind(from_id)
            .fetch_all(&mut **tx)
            .await?;
    for (track_id, mbid, artist_id, title_key) in tracks {
        let target = find_track_target(
            tx,
            artist_id,
            Some(to_id),
            mbid.as_deref(),
            &title_key,
            track_id,
        )
        .await?;
        let target = match target {
            Some(id) => Some(id),
            None => {
                find_track_target(
                    tx,
                    target_artist_id.0,
                    Some(to_id),
                    mbid.as_deref(),
                    &title_key,
                    track_id,
                )
                .await?
            }
        };
        if let Some(target_id) = target {
            merge_track(tx, track_id, target_id, now).await?;
        } else {
            sqlx::query("UPDATE tracks SET album_id = ?1 WHERE id = ?2")
                .bind(to_id)
                .bind(track_id)
                .execute(&mut **tx)
                .await?;
        }
    }
    sqlx::query("DELETE FROM albums WHERE id = ?1")
        .bind(from_id)
        .execute(&mut **tx)
        .await?;
    record_merge(
        tx,
        "album",
        from_id,
        to_id,
        "catalog identity merge",
        None,
        now,
    )
    .await
}

async fn merge_artist(
    tx: &mut Transaction<'_, Sqlite>,
    from_id: i64,
    to_id: i64,
    now: i64,
) -> Result<()> {
    let albums: Vec<(i64, Option<String>, String)> =
        sqlx::query_as("SELECT id, mbid, title_key FROM albums WHERE artist_id = ?1")
            .bind(from_id)
            .fetch_all(&mut **tx)
            .await?;
    for (album_id, mbid, title_key) in albums {
        let target: Option<(i64,)> = if let Some(mbid) = mbid.as_deref() {
            sqlx::query_as("SELECT id FROM albums WHERE mbid = ?1 AND id <> ?2 LIMIT 1")
                .bind(mbid)
                .bind(album_id)
                .fetch_optional(&mut **tx)
                .await?
        } else {
            sqlx::query_as(
                "SELECT id FROM albums WHERE mbid IS NULL AND artist_id = ?1 AND title_key = ?2 AND id <> ?3 LIMIT 1",
            )
            .bind(to_id)
            .bind(&title_key)
            .bind(album_id)
            .fetch_optional(&mut **tx)
            .await?
        };
        if let Some((target_id,)) = target {
            merge_album(tx, album_id, target_id, now).await?;
        } else {
            sqlx::query("UPDATE albums SET artist_id = ?1 WHERE id = ?2")
                .bind(to_id)
                .bind(album_id)
                .execute(&mut **tx)
                .await?;
        }
    }

    let tracks: Vec<(i64, Option<String>, Option<i64>, String)> =
        sqlx::query_as("SELECT id, mbid, album_id, title_key FROM tracks WHERE artist_id = ?1")
            .bind(from_id)
            .fetch_all(&mut **tx)
            .await?;
    for (track_id, mbid, album_id, title_key) in tracks {
        let target =
            find_track_target(tx, to_id, album_id, mbid.as_deref(), &title_key, track_id).await?;
        if let Some(target_id) = target {
            merge_track(tx, track_id, target_id, now).await?;
        } else {
            sqlx::query("UPDATE tracks SET artist_id = ?1 WHERE id = ?2")
                .bind(to_id)
                .bind(track_id)
                .execute(&mut **tx)
                .await?;
        }
    }
    sqlx::query("DELETE FROM artists WHERE id = ?1")
        .bind(from_id)
        .execute(&mut **tx)
        .await?;
    record_merge(
        tx,
        "artist",
        from_id,
        to_id,
        "catalog identity merge",
        None,
        now,
    )
    .await
}

async fn find_track_target(
    tx: &mut Transaction<'_, Sqlite>,
    artist_id: i64,
    album_id: Option<i64>,
    mbid: Option<&str>,
    title_key: &str,
    exclude: i64,
) -> Result<Option<i64>> {
    if let Some(mbid) = mbid {
        let row: Option<(i64,)> =
            sqlx::query_as("SELECT id FROM tracks WHERE mbid = ?1 AND id <> ?2 LIMIT 1")
                .bind(mbid)
                .bind(exclude)
                .fetch_optional(&mut **tx)
                .await?;
        return Ok(row.map(|(id,)| id));
    }
    find_mbidless_track(tx, artist_id, album_id, title_key, Some(exclude)).await
}

async fn record_merge(
    tx: &mut Transaction<'_, Sqlite>,
    entity_type: &str,
    from_id: i64,
    to_id: i64,
    reason: &str,
    collapsed_scrobbles: Option<i64>,
    now: i64,
) -> Result<()> {
    let details = collapsed_scrobbles.map(|count| format!("collapsed_scrobbles={count}"));
    sqlx::query(
        "INSERT INTO catalog_merges (entity_type, from_id, to_id, reason, details, merged_at)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
    )
    .bind(entity_type)
    .bind(from_id)
    .bind(to_id)
    .bind(reason)
    .bind(details.as_deref())
    .bind(now)
    .execute(&mut **tx)
    .await?;
    Ok(())
}

#[async_trait(?Send)]
impl ExportHistorySource for SqliteStore {
    async fn ensure_ready(&self) -> Result<()> {
        ScrobbleStore::ensure_ready(self).await
    }

    async fn account_name(&self) -> Result<Option<String>> {
        let pool = self.pool().await?;
        let row: Option<(String,)> = sqlx::query_as("SELECT username FROM profile WHERE id = 1")
            .fetch_optional(&pool)
            .await?;
        Ok(row.map(|(name,)| name))
    }

    async fn page(
        &self,
        after: Option<&ExportCursor>,
        filter: &ExportFilter,
        limit: usize,
    ) -> Result<ExportPage> {
        if limit == 0 {
            return Ok(ExportPage::default());
        }
        let pool = self.pool().await?;
        let after_timestamp = after.map(|cursor| cursor.timestamp_utc);
        let after_source_id = after.map(|cursor| cursor.source_id).unwrap_or(0);
        let bind_limit = i64::try_from(limit).unwrap_or(i64::MAX).saturating_add(1);
        let rows: Vec<(
            i64,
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
        )> = sqlx::query_as(
            "SELECT s.id, s.scrobbled_at, s.source, s.fetched_at,
                    a.name, a.mbid, a.url,
                    al.title, al.mbid, al.url,
                    t.title, t.mbid, t.url
             FROM scrobbles s
             JOIN tracks t ON t.id = s.track_id
             JOIN artists a ON a.id = t.artist_id
             LEFT JOIN albums al ON al.id = t.album_id
             WHERE (?1 IS NULL OR s.scrobbled_at >= ?1)
               AND (?2 IS NULL OR s.scrobbled_at <= ?2)
               AND (?3 IS NULL OR s.scrobbled_at > ?3 OR (s.scrobbled_at = ?3 AND s.id > ?4))
             ORDER BY s.scrobbled_at ASC, s.id ASC
             LIMIT ?5",
        )
        .bind(filter.from)
        .bind(filter.to)
        .bind(after_timestamp)
        .bind(after_source_id)
        .bind(bind_limit)
        .fetch_all(&pool)
        .await?;

        let has_more = rows.len() > limit;
        let items = rows
            .into_iter()
            .take(limit)
            .map(
                |(
                    source_id,
                    timestamp_utc,
                    source,
                    fetched_at_utc,
                    artist,
                    artist_mbid,
                    artist_url,
                    album,
                    album_mbid,
                    album_url,
                    title,
                    track_mbid,
                    track_url,
                )| ExportItem {
                    source_id,
                    listen: PortableListen {
                        title,
                        artist,
                        album,
                        track_mbid,
                        artist_mbid,
                        album_mbid,
                        track_url,
                        artist_url,
                        album_url,
                        timestamp_utc,
                        source,
                        fetched_at_utc,
                    },
                },
            )
            .collect::<Vec<_>>();
        let next_cursor = if has_more {
            items.last().map(|item| ExportCursor {
                timestamp_utc: item.listen.timestamp_utc,
                source_id: item.source_id,
            })
        } else {
            None
        };
        Ok(ExportPage { items, next_cursor })
    }
}

#[async_trait(?Send)]
impl ExportLedger for SqliteStore {
    async fn begin_run(&self, start: &ExportRunStart) -> Result<i64> {
        let pool = self.pool().await?;
        let result = sqlx::query(
            "INSERT INTO export_runs
                (destination, destination_account, mode, requested_from, requested_to, status, started_at, app_version)
             VALUES (?1, ?2, ?3, ?4, ?5, 'running', ?6, ?7)",
        )
        .bind(&start.destination)
        .bind(&start.destination_account)
        .bind(&start.mode)
        .bind(start.from)
        .bind(start.to)
        .bind(start.started_at)
        .bind(start.app_version.as_deref())
        .execute(&pool)
        .await?;
        Ok(result.last_insert_rowid())
    }

    async fn finish_run(&self, run_id: i64, finish: &ExportRunFinish) -> Result<()> {
        let pool = self.pool().await?;
        sqlx::query(
            "UPDATE export_runs
             SET status = ?1, finished_at = ?2, items_seen = ?3, items_sent = ?4,
                 items_skipped = ?5, items_failed = ?6, error_code = ?7
             WHERE id = ?8",
        )
        .bind(finish.status.as_str())
        .bind(finish.finished_at)
        .bind(finish.items_seen as i64)
        .bind(finish.items_sent as i64)
        .bind(finish.items_skipped as i64)
        .bind(finish.items_failed as i64)
        .bind(finish.error_code.as_deref())
        .bind(run_id)
        .execute(&pool)
        .await?;
        Ok(())
    }

    async fn reset_destination(&self, destination: &str, account: &str) -> Result<()> {
        let pool = self.pool().await?;
        sqlx::query("DELETE FROM export_items WHERE destination = ?1 AND destination_account = ?2")
            .bind(destination)
            .bind(account)
            .execute(&pool)
            .await?;
        Ok(())
    }

    async fn completed_source_ids(&self, destination: &str, account: &str) -> Result<HashSet<i64>> {
        let pool = self.pool().await?;
        let ids: Vec<(i64,)> = sqlx::query_as(
            "SELECT source_scrobble_id
             FROM export_items
             WHERE destination = ?1 AND destination_account = ?2 AND status = 'sent'",
        )
        .bind(destination)
        .bind(account)
        .fetch_all(&pool)
        .await?;
        Ok(ids.into_iter().map(|(id,)| id).collect())
    }

    async fn record_sent(
        &self,
        run_id: i64,
        destination: &str,
        account: &str,
        source_id: i64,
        remote_key: Option<&str>,
        updated_at: i64,
    ) -> Result<()> {
        let pool = self.pool().await?;
        sqlx::query(
            "INSERT INTO export_items
                (destination, destination_account, source_scrobble_id, status, remote_key,
                 payload_version, attempts, last_error_code, last_run_id, updated_at, sent_at)
             VALUES (?1, ?2, ?3, 'sent', ?4, 1, 1, NULL, ?5, ?6, ?6)
             ON CONFLICT (destination, destination_account, source_scrobble_id) DO UPDATE SET
                 status = 'sent',
                 remote_key = excluded.remote_key,
                 payload_version = excluded.payload_version,
                 attempts = export_items.attempts + 1,
                 last_error_code = NULL,
                 last_run_id = excluded.last_run_id,
                 updated_at = excluded.updated_at,
                 sent_at = excluded.sent_at",
        )
        .bind(destination)
        .bind(account)
        .bind(source_id)
        .bind(remote_key)
        .bind(run_id)
        .bind(updated_at)
        .execute(&pool)
        .await?;
        Ok(())
    }

    async fn record_failed(
        &self,
        run_id: i64,
        destination: &str,
        account: &str,
        source_id: i64,
        error_code: &str,
        updated_at: i64,
    ) -> Result<()> {
        let pool = self.pool().await?;
        sqlx::query(
            "INSERT INTO export_items
                (destination, destination_account, source_scrobble_id, status, remote_key,
                 payload_version, attempts, last_error_code, last_run_id, updated_at, sent_at)
             VALUES (?1, ?2, ?3, 'failed', NULL, 1, 1, ?4, ?5, ?6, NULL)
             ON CONFLICT (destination, destination_account, source_scrobble_id) DO UPDATE SET
                 status = 'failed',
                 remote_key = NULL,
                 attempts = export_items.attempts + 1,
                 last_error_code = excluded.last_error_code,
                 last_run_id = excluded.last_run_id,
                 updated_at = excluded.updated_at,
                 sent_at = NULL",
        )
        .bind(destination)
        .bind(account)
        .bind(source_id)
        .bind(error_code)
        .bind(run_id)
        .bind(updated_at)
        .execute(&pool)
        .await?;
        Ok(())
    }
}
