use num_format::Locale;

use rustfm_scraper::application::ports::{Reporter, StorageKind};
use rustfm_scraper::cli::presentation::ConsoleReporter;
use rustfm_scraper::domain::{Scrobble, Stats, UserProfile};

fn scrobble(timestamp_utc: i64) -> Scrobble {
    Scrobble {
        title: "Track".into(),
        artist: "Artist".into(),
        album: "Album".into(),
        loved: false,
        timestamp_utc,
        local_date: jiff::civil::date(2021, 1, 1),
        mbid: None,
    }
}

#[test]
fn presenter_formats_profile_and_storage_messages() {
    let mut reporter = ConsoleReporter::with_locale(Vec::new(), Locale::en);

    reporter
        .profile(&UserProfile {
            name: "tester".into(),
            play_count: 1_234,
        })
        .unwrap();
    reporter
        .existing_storage_missing("tester", StorageKind::Database)
        .unwrap();
    reporter
        .existing_storage_missing("tester", StorageKind::File)
        .unwrap();

    let output = String::from_utf8(reporter.into_inner()).unwrap();
    assert!(output.contains("Username: tester"));
    assert!(output.contains("Number of scrobbles: 1,234"));
    assert!(output.contains("Existing Sqlite database not found. Creating one now..."));
    assert!(output.contains("Existing file for `tester` not found. Creating new file..."));
}

#[test]
fn presenter_formats_save_counts_and_mismatch() {
    let mut reporter = ConsoleReporter::with_locale(Vec::new(), Locale::en);
    reporter.saving_new_tracks(1).unwrap();
    reporter.saving_new_tracks(2).unwrap();
    reporter.saving_tracks(3).unwrap();
    reporter.saved(1, 1, false).unwrap();
    reporter.saved(2, 5, false).unwrap();
    reporter.saved(2, 5, true).unwrap();

    let output = String::from_utf8(reporter.into_inner()).unwrap();
    assert!(output.contains("Saving one new track to existing file..."));
    assert!(output.contains("Saving 2 new tracks to existing file..."));
    assert!(output.contains("Saving 3 tracks to file..."));
    assert!(output.contains("One scrobble saved"));
    assert!(output.contains("2 scrobbles were saved to the file, when 5 scrobbles were expected."));
    assert!(output.contains("2 scrobbles saved."));
}

#[test]
fn presenter_formats_stats_with_locale() {
    let mut reporter = ConsoleReporter::with_locale(Vec::new(), Locale::en);
    let stats = Stats::new(&[scrobble(1_609_502_400), scrobble(1_610_280_000)]);
    reporter.stats(&stats).unwrap();

    let output = String::from_utf8(reporter.into_inner()).unwrap();
    assert!(output.contains("STATS:"));
    assert!(output.contains("Average Tracks Per Day:"));
    assert!(output.contains("Best Month: January-2021 (2 scrobbles)"));
}
