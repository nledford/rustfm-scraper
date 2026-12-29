use rustfm_scraper::domain::{History, Scrobble, Stats, window};

fn scrobble(timestamp_utc: i64, day: i8) -> Scrobble {
    Scrobble {
        title: "Track".into(),
        artist: "Artist".into(),
        album: "Album".into(),
        loved: false,
        timestamp_utc,
        local_date: jiff::civil::date(2021, 1, day),
        mbid: None,
    }
}

#[test]
fn history_sorts_newest_first_and_removes_duplicates() {
    let older = scrobble(1_609_502_400, 1);
    let newer = scrobble(1_610_280_000, 10);

    let history = History::new(vec![older.clone(), newer.clone(), older]);

    assert_eq!(history.len(), 2);
    assert_eq!(
        history.most_recent().map(|s| s.timestamp_utc),
        Some(newer.timestamp_utc)
    );
    assert_eq!(history.as_slice()[1].timestamp_utc, 1_609_502_400);
}

#[test]
fn history_append_merges_and_deduplicates() {
    let mut history = History::new(vec![scrobble(1_609_502_400, 1)]);
    history.append(vec![
        scrobble(1_610_280_000, 10),
        scrobble(1_609_502_400, 1),
    ]);

    assert_eq!(history.len(), 2);
    assert_eq!(history.most_recent().unwrap().timestamp_utc, 1_610_280_000);
}

#[test]
fn stats_same_day_are_finite() {
    let history = History::new(vec![scrobble(1_609_502_400, 1), scrobble(1_609_506_000, 1)]);

    let stats = Stats::new(history.as_slice());

    assert!(stats.average_tracks_per_day.is_finite());
    assert!(stats.average_tracks_per_week.is_finite());
    assert!(stats.average_tracks_per_month.is_finite());
    assert!(stats.average_tracks_per_year.is_finite());
    assert_eq!(stats.best_month, ("January-2021".to_string(), 2));
}

#[test]
fn stats_use_local_dates_and_month_labels() {
    let history = History::new(vec![
        scrobble(1_609_502_400, 1),
        scrobble(1_610_280_000, 10),
    ]);

    let stats = Stats::new(history.as_slice());

    assert_eq!(stats.best_month, ("January-2021".to_string(), 2));
    assert!((stats.average_tracks_per_day - 2.0 / 9.0).abs() < f64::EPSILON);
}

#[test]
fn window_prefers_current_day_then_saved_then_database_then_from() {
    assert_eq!(window::min_timestamp(true, 100, 10, Some(200), 300), 100);
    assert_eq!(window::min_timestamp(false, 100, 10, Some(200), 300), 209);
    assert_eq!(window::min_timestamp(false, 100, 10, None, 300), 300);
    assert_eq!(window::min_timestamp(false, 100, 10, None, 0), 10);
}
