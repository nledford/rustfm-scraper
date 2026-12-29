use serde::Serialize;
use sqlx::SqlitePool;
use sqlx::sqlite::SqliteConnectOptions;

use rustfm_scraper::application::ports::ScrobbleStore;
use rustfm_scraper::domain::{History, Scrobble};
use rustfm_scraper::infrastructure::storage::{ScrobbleRecord, SqliteStore};

#[derive(Serialize)]
struct OldSavedScrobble<'a> {
    title: &'a str,
    artist: &'a str,
    album: &'a str,
    loved: bool,
    datetime_local: &'a str,
    timestamp_utc: i64,
}

fn sample() -> Scrobble {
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

#[test]
fn saved_scrobble_backward_compatible_and_roundtrips() {
    let scrobble = sample();
    let record = ScrobbleRecord::from_scrobble(&scrobble).unwrap();

    // Old JSON without mbid.
    let mut value = serde_json::to_value(&record).unwrap();
    value.as_object_mut().unwrap().remove("mbid");
    let old_record: ScrobbleRecord = serde_json::from_value(value).unwrap();
    let old = old_record.into_scrobble().unwrap();
    assert!(old.mbid.is_none());

    // New JSON with mbid.
    let json = serde_json::to_string(&record).unwrap();
    let new_record: ScrobbleRecord = serde_json::from_str(&json).unwrap();
    let new = new_record.into_scrobble().unwrap();
    assert_eq!(new.mbid.as_deref(), Some("mbid-123"));

    // Old CSV without mbid.
    let old = OldSavedScrobble {
        title: &record.title,
        artist: &record.artist,
        album: &record.album,
        loved: record.loved,
        datetime_local: &record.datetime_local,
        timestamp_utc: record.timestamp_utc,
    };
    let mut writer = csv::Writer::from_writer(vec![]);
    writer.serialize(&old).unwrap();
    let data = String::from_utf8(writer.into_inner().unwrap()).unwrap();
    let mut reader = csv::Reader::from_reader(data.as_bytes());
    let parsed_record: ScrobbleRecord = reader.deserialize().next().unwrap().unwrap();
    let parsed = parsed_record.into_scrobble().unwrap();
    assert!(parsed.mbid.is_none());

    // New CSV with mbid.
    let mut writer = csv::Writer::from_writer(vec![]);
    writer.serialize(&record).unwrap();
    let data = String::from_utf8(writer.into_inner().unwrap()).unwrap();
    let mut reader = csv::Reader::from_reader(data.as_bytes());
    let parsed_record: ScrobbleRecord = reader.deserialize().next().unwrap().unwrap();
    let parsed = parsed_record.into_scrobble().unwrap();
    assert_eq!(parsed.mbid.as_deref(), Some("mbid-123"));
}

#[tokio::test]
async fn sqlite_migration_preserves_rows_and_stores_mbid() {
    let dir = std::env::temp_dir().join(format!("rfm-mbid-check-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let store = SqliteStore::new(&dir);

    // Build an old database without the mbid column.
    let options = SqliteConnectOptions::new()
        .filename(store.path("tester"))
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
    let pool = store.pool("tester").await.unwrap();
    let (count,): (i64,) = sqlx::query_as("SELECT COUNT(*) FROM scrobbles")
        .fetch_one(&pool)
        .await
        .unwrap();
    assert_eq!(count, 1);
    pool.close().await;

    let history = History::new(vec![sample()]);
    let mut empty = History::default();
    assert_eq!(
        store
            .append("tester", &mut empty, history.as_slice())
            .await
            .unwrap(),
        2
    );

    let rows: Vec<(String, Option<String>)> =
        sqlx::query_as("SELECT track, mbid FROM scrobbles ORDER BY timestamp_utc")
            .fetch_all(&store.pool("tester").await.unwrap())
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
    store.ensure_ready("fresh").await.unwrap();
    let fresh = store.pool("fresh").await.unwrap();
    let columns: Vec<(String,)> = sqlx::query_as("SELECT name FROM pragma_table_info('scrobbles')")
        .fetch_all(&fresh)
        .await
        .unwrap();
    assert!(columns.iter().any(|(name,)| name == "mbid"));
    fresh.close().await;

    std::fs::remove_dir_all(dir).unwrap();
}
