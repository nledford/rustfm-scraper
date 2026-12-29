use rustfm_scraper::infrastructure::lastfm::dto::recent_tracks::{Attr, RecentTracksResponse};
use rustfm_scraper::infrastructure::lastfm::dto::user::UserResponse;
use rustfm_scraper::infrastructure::lastfm::dto::{ApiResponse, ErrorResponse};
use rustfm_scraper::infrastructure::lastfm::mapping::{
    scrobble_from_track, user_profile_from_user,
};

const ARTIST_MBID: &str = "11111111-1111-1111-1111-111111111111";
const ALBUM_MBID: &str = "22222222-2222-2222-2222-222222222222";
const TRACK_MBID: &str = "33333333-3333-3333-3333-333333333333";
const FETCHED_AT: i64 = 1_650_000_000;

fn recent_tracks_response() -> ApiResponse<RecentTracksResponse> {
    serde_json::from_value(serde_json::json!({
        "recenttracks": {
            "@attr": {
                "page": "1",
                "perPage": "50",
                "user": "alice",
                "total": "2",
                "totalPages": "1"
            },
            "track": [
                {
                    "artist": { "url": "https://last.fm/artist", "mbid": ARTIST_MBID, "name": "Artist" },
                    "album": { "mbid": ALBUM_MBID, "#text": "Album" },
                    "streamable": "0",
                    "date": { "uts": "1609502400", "#text": "1 Jan 2021, 12:00" },
                    "name": "Track",
                    "url": "https://last.fm/track",
                    "mbid": "",
                    "loved": "1"
                },
                {
                    "@attr": { "nowplaying": "true" },
                    "artist": { "url": "", "mbid": "", "name": "Artist" },
                    "album": { "mbid": "", "#text": "Album" },
                    "streamable": "0",
                    "date": { "uts": "1609502500", "#text": "1 Jan 2021, 12:01" },
                    "name": "Now Playing",
                    "mbid": TRACK_MBID,
                    "loved": "0"
                }
            ]
        }
    }))
    .unwrap()
}

#[test]
fn recent_tracks_dto_exposes_attr_counts_and_loved_tristate() {
    let response = recent_tracks_response();
    let payload = match response {
        ApiResponse::Success(payload) => payload,
        ApiResponse::Failure(error) => panic!("unexpected failure: {}", error.message),
    };

    assert_eq!(payload.recent_tracks.attr.page().unwrap(), 1);
    assert_eq!(payload.recent_tracks.attr.per_page().unwrap(), 50);
    assert_eq!(payload.recent_tracks.attr.total_tracks().unwrap(), 2);
    assert_eq!(payload.recent_tracks.attr.total_pages().unwrap(), 1);
    assert_eq!(payload.recent_tracks.tracks.len(), 2);

    let track = &payload.recent_tracks.tracks[0];
    assert_eq!(track.loved().unwrap(), Some(true));
    assert!(!track.now_playing());
    assert!(payload.recent_tracks.tracks[1].now_playing());
    assert_eq!(
        payload.recent_tracks.tracks[1].loved().unwrap(),
        Some(false)
    );
}

#[test]
fn recent_tracks_dto_maps_to_scrobbles_with_mbids_urls_and_loved() {
    let response = recent_tracks_response();
    let payload = match response {
        ApiResponse::Success(payload) => payload,
        ApiResponse::Failure(error) => panic!("unexpected failure: {}", error.message),
    };

    let track = &payload.recent_tracks.tracks[0];
    let scrobble = scrobble_from_track(track, FETCHED_AT).unwrap();
    assert_eq!(scrobble.title(), "Track");
    assert_eq!(scrobble.artist(), "Artist");
    assert_eq!(scrobble.album(), Some("Album"));
    assert_eq!(scrobble.track_mbid(), None);
    assert_eq!(scrobble.artist_mbid(), Some(ARTIST_MBID));
    assert_eq!(scrobble.album_mbid(), Some(ALBUM_MBID));
    assert_eq!(scrobble.track_url(), Some("https://last.fm/track"));
    assert_eq!(scrobble.artist_url(), Some("https://last.fm/artist"));
    assert_eq!(scrobble.album_url(), None);
    assert_eq!(scrobble.loved(), Some(true));
    assert_eq!(scrobble.loved_observed_at(), Some(FETCHED_AT));
    assert_eq!(scrobble.timestamp_utc(), 1_609_502_400);
    assert_eq!(scrobble.source(), "lastfm");
    assert_eq!(scrobble.fetched_at_utc(), FETCHED_AT);

    let playing = &payload.recent_tracks.tracks[1];
    let scrobble = scrobble_from_track(playing, FETCHED_AT).unwrap();
    assert_eq!(scrobble.track_mbid(), Some(TRACK_MBID));
    assert_eq!(scrobble.artist_mbid(), None);
    assert_eq!(scrobble.album_mbid(), None);
    assert_eq!(scrobble.loved(), Some(false));
    assert_eq!(scrobble.loved_observed_at(), Some(FETCHED_AT));
    assert_eq!(scrobble.timestamp_utc(), 1_609_502_500);
}

#[test]
fn recent_tracks_dto_without_loved_maps_loved_as_absent() {
    let mut response = recent_tracks_response();
    let ApiResponse::Success(payload) = &mut response else {
        panic!("expected success response");
    };
    payload.recent_tracks.tracks[0].loved = None;

    let scrobble = scrobble_from_track(&payload.recent_tracks.tracks[0], FETCHED_AT).unwrap();
    assert_eq!(scrobble.loved(), None);
    assert_eq!(scrobble.loved_observed_at(), None);
}

#[test]
fn recent_tracks_dto_without_date_cannot_map_to_scrobble() {
    let mut track = recent_tracks_response();
    let ApiResponse::Success(payload) = &mut track else {
        panic!("expected success response");
    };
    payload.recent_tracks.tracks[0].date = None;

    let result = scrobble_from_track(&payload.recent_tracks.tracks[0], FETCHED_AT);
    assert!(result.is_err());
}

#[test]
fn recent_tracks_dto_with_invalid_mbid_fails_mapping() {
    let mut response = recent_tracks_response();
    let ApiResponse::Success(payload) = &mut response else {
        panic!("expected success response");
    };
    payload.recent_tracks.tracks[1].mbid = "not-a-uuid".into();

    let result = scrobble_from_track(&payload.recent_tracks.tracks[1], FETCHED_AT);
    assert!(result.is_err());
}

#[test]
fn user_response_dto_maps_to_user_profile() {
    let response: ApiResponse<UserResponse> = serde_json::from_value(serde_json::json!({
        "user": {
            "id": "42",
            "playlists": "0",
            "playcount": "1234",
            "gender": "n",
            "name": "alice",
            "subscriber": "0",
            "url": "https://www.last.fm/user/alice",
            "country": "US",
            "registered": { "unixtime": "1600000000" },
            "type": "user",
            "age": "0",
            "realname": "Alice"
        }
    }))
    .unwrap();

    let payload = match response {
        ApiResponse::Success(payload) => payload,
        ApiResponse::Failure(error) => panic!("unexpected failure: {}", error.message),
    };

    let profile = user_profile_from_user(payload.user).unwrap();
    assert_eq!(profile.lastfm_id.as_deref(), Some("42"));
    assert_eq!(profile.name, "alice");
    assert_eq!(profile.play_count, 1234);
    assert_eq!(
        profile.profile_url.as_deref(),
        Some("https://www.last.fm/user/alice")
    );
    assert_eq!(profile.registered_at, Some(1_600_000_000));
}

#[test]
fn user_response_dto_omits_optional_profile_fields() {
    let response: ApiResponse<UserResponse> = serde_json::from_value(serde_json::json!({
        "user": {
            "playcount": "7",
            "name": "bob",
            "url": " ",
            "registered": { "unixtime": "" }
        }
    }))
    .unwrap();

    let ApiResponse::Success(payload) = response else {
        panic!("expected success response");
    };
    let profile = user_profile_from_user(payload.user).unwrap();
    assert_eq!(profile.lastfm_id, None);
    assert_eq!(profile.profile_url, None);
    assert_eq!(profile.registered_at, None);
    assert_eq!(profile.play_count, 7);
}

#[test]
fn api_error_response_is_parsed_as_failure() {
    let response: ApiResponse<UserResponse> = serde_json::from_value(serde_json::json!({
        "error": 6,
        "message": "User not found"
    }))
    .unwrap();

    match response {
        ApiResponse::Failure(ErrorResponse { error, message }) => {
            assert_eq!(error, 6);
            assert_eq!(message, "User not found");
        }
        ApiResponse::Success(_) => panic!("expected failure response"),
    }
}

#[test]
fn user_response_mapping_rejects_invalid_profile_values() {
    let base = serde_json::json!({
        "user": {
            "id": "user-1",
            "playcount": "10",
            "name": "alice",
            "url": "https://example.invalid/alice",
            "registered": { "unixtime": "100" }
        }
    });
    let response: ApiResponse<UserResponse> = serde_json::from_value(base.clone()).unwrap();
    let ApiResponse::Success(payload) = response else {
        panic!("expected success");
    };
    assert!(user_profile_from_user(payload.user).is_ok());

    for (field, value) in [
        ("playcount", serde_json::json!("-1")),
        ("playcount", serde_json::json!("not-a-number")),
        ("name", serde_json::json!("   ")),
        ("registered", serde_json::json!({"unixtime": "-5"})),
        ("registered", serde_json::json!({"unixtime": "bad"})),
    ] {
        let mut invalid = base.clone();
        invalid["user"][field] = value;
        let response: ApiResponse<UserResponse> = serde_json::from_value(invalid).unwrap();
        let ApiResponse::Success(payload) = response else {
            panic!("expected success");
        };
        assert!(
            user_profile_from_user(payload.user).is_err(),
            "expected invalid {field} to fail"
        );
    }
}

#[test]
fn pagination_metadata_rejects_missing_malformed_and_negative_values() {
    let missing: Attr = serde_json::from_value(serde_json::json!({
        "page": "1",
        "perPage": "50",
        "user": "alice",
        "total": "0"
    }))
    .unwrap();
    assert!(missing.total_pages().is_err());

    let malformed: Attr = serde_json::from_value(serde_json::json!({
        "page": "nope",
        "perPage": "500",
        "user": "alice",
        "total": "-1",
        "totalPages": "-2"
    }))
    .unwrap();
    assert!(malformed.page().is_err());
    assert!(malformed.per_page().is_err());
    assert!(malformed.total_tracks().is_err());
    assert!(malformed.total_pages().is_err());
}

#[test]
fn recent_tracks_dto_tolerates_missing_optional_fields_and_non_ascii_names() {
    let response: RecentTracksResponse = serde_json::from_value(serde_json::json!({
        "recenttracks": {
            "@attr": {
                "page": "1",
                "perPage": "50",
                "user": "alice",
                "total": "1",
                "totalPages": "1"
            },
            "track": [{
                "artist": { "name": "Årtist" },
                "album": {},
                "date": { "uts": "1609502400" },
                "name": "曲名"
            }]
        }
    }))
    .unwrap();

    let track = &response.recent_tracks.tracks[0];
    assert_eq!(track.loved().unwrap(), None);
    assert!(!track.now_playing());
    let scrobble =
        rustfm_scraper::infrastructure::lastfm::mapping::scrobble_from_track(track, 10).unwrap();
    assert_eq!(scrobble.title(), "曲名");
    assert_eq!(scrobble.artist(), "Årtist");
    assert_eq!(scrobble.album(), None);
    assert_eq!(scrobble.track_mbid(), None);
    assert_eq!(scrobble.artist_mbid(), None);
    assert_eq!(scrobble.album_mbid(), None);
    assert_eq!(scrobble.loved(), None);
}
