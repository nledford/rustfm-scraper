use jiff::tz::TimeZone;

use rustfm_scraper::domain::{History, Scrobble, ScrobbleSeed, Stats, window};

fn scrobble(timestamp_utc: i64, title: &str) -> Scrobble {
    Scrobble::new(ScrobbleSeed {
        title: title.into(),
        artist: "Artist".into(),
        album: Some("Album".into()),
        track_mbid: None,
        artist_mbid: None,
        album_mbid: None,
        track_url: None,
        artist_url: None,
        album_url: None,
        loved: Some(false),
        loved_observed_at: Some(timestamp_utc.max(1)),
        timestamp_utc,
        source: "lastfm".into(),
        fetched_at_utc: timestamp_utc.max(1),
    })
    .unwrap()
}

#[test]
fn history_sorts_newest_first_and_removes_duplicates() {
    let older = scrobble(1_609_502_400, "Track");
    let newer = scrobble(1_610_280_000, "Track");

    let history = History::new(vec![older.clone(), newer.clone(), older]);

    assert_eq!(history.len(), 2);
    assert_eq!(
        history.most_recent().map(|s| s.timestamp_utc()),
        Some(newer.timestamp_utc())
    );
    assert_eq!(history.as_slice()[1].timestamp_utc(), 1_609_502_400);
}

#[test]
fn history_append_merges_and_deduplicates() {
    let mut history = History::new(vec![scrobble(1_609_502_400, "Track")]);
    history.append(vec![
        scrobble(1_610_280_000, "Track"),
        scrobble(1_609_502_400, "Track"),
    ]);

    assert_eq!(history.len(), 2);
    assert_eq!(
        history.most_recent().unwrap().timestamp_utc(),
        1_610_280_000
    );
}

#[test]
fn stats_same_day_are_finite() {
    let history = History::new(vec![
        scrobble(1_609_502_400, "Track"),
        scrobble(1_609_506_000, "Track"),
    ]);

    let stats = Stats::new(history.as_slice(), &TimeZone::UTC).unwrap();

    assert!(stats.average_tracks_per_day.is_finite());
    assert!(stats.average_tracks_per_week.is_finite());
    assert!(stats.average_tracks_per_month.is_finite());
    assert!(stats.average_tracks_per_year.is_finite());
    assert_eq!(stats.best_month, ("January-2021".to_string(), 2));
}

#[test]
fn stats_use_lastfm_day_spacing_for_averages() {
    let history = History::new(vec![
        scrobble(1_609_502_400, "Track"),
        scrobble(1_610_280_000, "Track"),
    ]);

    let stats = Stats::new(history.as_slice(), &TimeZone::UTC).unwrap();

    assert_eq!(stats.best_month, ("January-2021".to_string(), 2));
    assert!((stats.average_tracks_per_day - 2.0 / 9.0).abs() < f64::EPSILON);
}

#[test]
fn history_generate_stats_uses_supplied_time_zone() {
    // 2020-12-31 20:00 UTC: December in UTC, January in UTC+5.
    let timestamp_utc = 1_609_448_000;
    let history = History::new(vec![scrobble(timestamp_utc, "Track")]);

    let utc_stats = history.generate_stats(&TimeZone::UTC).unwrap();
    assert_eq!(utc_stats.best_month, ("December-2020".to_string(), 1));

    let karachi = TimeZone::get("Asia/Karachi").unwrap();
    let local_stats = history.generate_stats(&karachi).unwrap();
    assert_eq!(local_stats.best_month, ("January-2021".to_string(), 1));
}

#[test]
fn scrobble_validates_seed_and_normalizes_optional_fields() {
    let scrobble = Scrobble::new(ScrobbleSeed {
        title: "  Track  ".into(),
        artist: " Artist ".into(),
        album: Some("   ".into()),
        track_mbid: Some("ABCDEFAB-CDEF-ABCD-EFAB-CDEFABCDEFAB".into()),
        artist_mbid: Some("".into()),
        album_mbid: None,
        track_url: Some("  https://example.invalid/track  ".into()),
        artist_url: Some("   ".into()),
        album_url: None,
        loved: None,
        loved_observed_at: None,
        timestamp_utc: 100,
        source: " lastfm ".into(),
        fetched_at_utc: 200,
    })
    .unwrap();

    assert_eq!(scrobble.title(), "Track");
    assert_eq!(scrobble.artist(), "Artist");
    assert_eq!(scrobble.album(), None);
    assert_eq!(
        scrobble.track_mbid(),
        Some("abcdefab-cdef-abcd-efab-cdefabcdefab")
    );
    assert_eq!(scrobble.artist_mbid(), None);
    assert_eq!(scrobble.track_url(), Some("https://example.invalid/track"));
    assert_eq!(scrobble.artist_url(), None);
    assert_eq!(scrobble.loved(), None);
    assert_eq!(scrobble.source(), "lastfm");
    assert_eq!(scrobble.fetched_at_utc(), 200);

    let empty_title = Scrobble::new(ScrobbleSeed {
        title: " ".into(),
        artist: "Artist".into(),
        album: None,
        track_mbid: None,
        artist_mbid: None,
        album_mbid: None,
        track_url: None,
        artist_url: None,
        album_url: None,
        loved: None,
        loved_observed_at: None,
        timestamp_utc: 100,
        source: "lastfm".into(),
        fetched_at_utc: 200,
    });
    assert!(empty_title.is_err());
}

#[test]
fn window_prefers_current_day_then_saved_then_database_then_from() {
    assert_eq!(window::min_timestamp(true, 100, 10, Some(200), 300), 100);
    assert_eq!(window::min_timestamp(false, 100, 10, Some(200), 300), 209);
    assert_eq!(window::min_timestamp(false, 100, 10, None, 300), 300);
    assert_eq!(window::min_timestamp(false, 100, 10, None, 0), 10);
}
