use std::collections::HashSet;

use proptest::prelude::*;
use rustfm_scraper::domain::normalize::{optional_text, text_key};
use rustfm_scraper::domain::{History, Scrobble, ScrobbleSeed};
use rustfm_scraper::infrastructure::storage::record::ScrobbleRecord;

fn scrobble(timestamp_utc: i64, title: &str, album: Option<&str>) -> Scrobble {
    Scrobble::new(ScrobbleSeed {
        title: title.into(),
        artist: "Artist".into(),
        album: album.map(str::to_string),
        track_mbid: None,
        artist_mbid: None,
        album_mbid: None,
        track_url: None,
        artist_url: None,
        album_url: None,
        loved: None,
        loved_observed_at: None,
        timestamp_utc,
        source: "lastfm".into(),
        fetched_at_utc: 1,
    })
    .unwrap()
}

proptest! {
    #[test]
    fn history_order_and_dedup_are_idempotent(
        items in prop::collection::vec(
            (0_i64..10_000, "[A-Za-z][A-Za-z0-9 ]{0,12}", prop::option::of("[A-Za-z][A-Za-z0-9 ]{0,12}")),
            0..80,
        )
    ) {
        let scrobbles = items
            .iter()
            .map(|(timestamp, title, album)| scrobble(*timestamp, title, album.as_deref()))
            .collect::<Vec<_>>();
        let history = History::new(scrobbles.clone());
        let expected_unique: HashSet<_> = scrobbles.iter().map(Scrobble::identity).collect();
        prop_assert_eq!(history.len(), expected_unique.len());
        let ordered = history
            .as_slice()
            .windows(2)
            .all(|pair| pair[0].timestamp_utc() >= pair[1].timestamp_utc());
        prop_assert!(ordered);

        let again = History::new(history.as_slice().to_vec());
        prop_assert_eq!(again.len(), history.len());
        prop_assert_eq!(
            again.as_slice().iter().map(Scrobble::identity).collect::<Vec<_>>(),
            history.as_slice().iter().map(Scrobble::identity).collect::<Vec<_>>()
        );

        let mut appended = history.clone();
        appended.append(history.as_slice().iter().cloned());
        prop_assert_eq!(appended.len(), history.len());
    }

    #[test]
    fn text_and_optional_text_normalization_is_stable(
        value in "[A-Za-z][A-Za-z0-9 　]{0,30}"
    ) {
        let key = text_key(&value);
        prop_assert_eq!(text_key(&key), key.clone());
        prop_assert_eq!(text_key(&format!("  {value}  ")), key);
        prop_assert_eq!(optional_text(&format!("  {value}  ")), Some(value.trim().to_string()));
        prop_assert_eq!(optional_text("   "), None);
    }

    #[test]
    fn scrobble_record_round_trip_preserves_values(
        timestamp_utc in 0_i64..4_000_000_000,
        fetched_at_utc in 0_i64..4_000_000_000,
        title in "[A-Za-z][A-Za-z0-9 ]{0,24}",
        album in prop::option::of("[A-Za-z][A-Za-z0-9 ]{0,24}"),
        track_mbid in prop::option::of("[0-9a-f]{8}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{4}-[0-9a-f]{12}"),
        track_url in prop::option::of("https://example\\.invalid/[a-z]{1,12}"),
        loved in prop::option::of(any::<bool>()),
    ) {
        let observed = loved.map(|_| fetched_at_utc);
        let original = Scrobble::new(ScrobbleSeed {
            title,
            artist: "Artist".into(),
            album,
            track_mbid,
            artist_mbid: None,
            album_mbid: None,
            track_url,
            artist_url: None,
            album_url: None,
            loved,
            loved_observed_at: observed,
            timestamp_utc,
            source: "lastfm".into(),
            fetched_at_utc,
        }).unwrap();
        let record = ScrobbleRecord::from_scrobble(&original).unwrap();
        let decoded = record.into_scrobble().unwrap();
        prop_assert_eq!(decoded, original);
    }
}
