//! SQLite implementations of the export source and ledger ports.
use std::collections::HashSet;

use anyhow::Result;
use async_trait::async_trait;

use crate::application::export::{
    ExportCursor, ExportFilter, ExportItem, ExportPage, PortableListen,
};
use crate::application::ports::{
    ExportHistorySource, ExportLedger, ExportRunFinish, ExportRunStart, ScrobbleStore,
};

use super::SqliteStore;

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
