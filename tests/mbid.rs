use chrono::{Local, TimeZone};
use serde::Serialize;
use sqlx::SqlitePool;
use sqlx::sqlite::SqliteConnectOptions;

use rustfm_scraper::data::db;
use rustfm_scraper::models::saved_scrobbles::{SavedScrobble, SavedScrobbles};

#[derive(Serialize)]
struct OldSavedScrobble<'a> {
    title: &'a str,
    artist: &'a str,
    album: &'a str,
    loved: bool,
    datetime_local: chrono::DateTime<Local>,
    timestamp_utc: i64,
}

fn sample() -> SavedScrobble {
    SavedScrobble {
        title: "Track".into(),
        artist: "Artist".into(),
        album: "Album".into(),
        loved: true,
        datetime_local: Local.with_ymd_and_hms(2021, 1, 1, 0, 0, 0).unwrap(),
        timestamp_utc: 1_609_459_200,
        mbid: Some("mbid-123".into()),
    }
}

#[test]
fn saved_scrobble_backward_compatible_and_roundtrips() {
    let scrobble = sample();

    // Old JSON without mbid.
    let mut value = serde_json::to_value(&scrobble).unwrap();
    value.as_object_mut().unwrap().remove("mbid");
    let old: SavedScrobble = serde_json::from_value(value).unwrap();
    assert!(old.mbid.is_none());

    // New JSON with mbid.
    let json = serde_json::to_string(&scrobble).unwrap();
    let new: SavedScrobble = serde_json::from_str(&json).unwrap();
    assert_eq!(new.mbid.as_deref(), Some("mbid-123"));

    // Old CSV without mbid.
    let old = OldSavedScrobble {
        title: &scrobble.title,
        artist: &scrobble.artist,
        album: &scrobble.album,
        loved: scrobble.loved,
        datetime_local: scrobble.datetime_local,
        timestamp_utc: scrobble.timestamp_utc,
    };
    let mut writer = csv::Writer::from_writer(vec![]);
    writer.serialize(&old).unwrap();
    let data = String::from_utf8(writer.into_inner().unwrap()).unwrap();
    let mut reader = csv::Reader::from_reader(data.as_bytes());
    let parsed: SavedScrobble = reader.deserialize().next().unwrap().unwrap();
    assert!(parsed.mbid.is_none());

    // New CSV with mbid.
    let mut writer = csv::Writer::from_writer(vec![]);
    writer.serialize(&scrobble).unwrap();
    let data = String::from_utf8(writer.into_inner().unwrap()).unwrap();
    let mut reader = csv::Reader::from_reader(data.as_bytes());
    let parsed: SavedScrobble = reader.deserialize().next().unwrap().unwrap();
    assert_eq!(parsed.mbid.as_deref(), Some("mbid-123"));
}

#[tokio::test]
async fn sqlite_migration_preserves_rows_and_stores_mbid() {
    let dir = std::env::temp_dir().join(format!("rfm-mbid-check-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let original = std::env::current_dir().unwrap();
    std::env::set_current_dir(&dir).unwrap();

    // Build an old database without the mbid column.
    let options = SqliteConnectOptions::new()
        .filename("tester.db")
        .create_if_missing(true);
    let pool = SqlitePool::connect_with(options).await.unwrap();
    sqlx::raw_sql(include_str!("../migrations/20210603134630_scrobbles.sql"))
        .execute(&pool)
        .await
        .unwrap();
    sqlx::raw_sql(include_str!(
        "../migrations/20210624134916_all_dates_view.sql"
    ))
    .execute(&pool)
    .await
    .unwrap();
    sqlx::query(
        "INSERT INTO scrobbles (track, artist, album, loved, timestamp_utc) VALUES ('Old', 'Artist', 'Album', 0, 100)",
    )
    .execute(&pool)
    .await
    .unwrap();
    pool.close().await;

    // Opening through the app migrates the existing database in place.
    let pool = db::get_sqlite_pool("tester").await.unwrap();
    let (count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM scrobbles")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(count, 1);

    let scrobbles = SavedScrobbles::new(vec![sample()]);
    assert_eq!(db::insert_scrobbles(&scrobbles, &pool).await.unwrap(), 1);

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

    // New database creation includes the column.
    db::build_sqlite_database("fresh").await.unwrap();
    let fresh = db::get_sqlite_pool("fresh").await.unwrap();
    let columns: Vec<(String,)> = sqlx::query_as("SELECT name FROM pragma_table_info('scrobbles')")
        .fetch_all(&fresh)
        .await
        .unwrap();
    assert!(columns.iter().any(|(name,)| name == "mbid"));

    pool.close().await;
    fresh.close().await;
    std::env::set_current_dir(original).unwrap();
    std::fs::remove_dir_all(dir).unwrap();
}
