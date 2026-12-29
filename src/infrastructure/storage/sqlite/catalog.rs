//! Catalog identity resolution and merge bookkeeping for scrobbles.
//!
//! Helpers operate on an existing SQLite transaction so the caller owns
//! atomicity and rollback boundaries.
use anyhow::Result;
use sqlx::{Sqlite, Transaction};

use crate::domain::{Scrobble, text_key};

/// Insert scrobbles idempotently, resolving artist/album/track catalog rows.
pub(super) async fn insert_scrobbles(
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
