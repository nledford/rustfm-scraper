use jiff::civil::date;
use jiff::tz::TimeZone;

use rustfm_scraper::infrastructure::lastfm::dto::recent_tracks::RecentTracksResponse;
use rustfm_scraper::infrastructure::lastfm::dto::user::UserResponse;
use rustfm_scraper::infrastructure::lastfm::dto::{ApiResponse, ErrorResponse};
use rustfm_scraper::infrastructure::lastfm::mapping::{
    scrobble_from_track_in_time_zone, user_profile_from_user,
};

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
                    "artist": { "url": "https://last.fm/artist", "mbid": "artist-mbid", "name": "Artist" },
                    "album": { "mbid": "album-mbid", "#text": "Album" },
                    "streamable": "0",
                    "date": { "uts": "1609502400", "#text": "1 Jan 2021, 12:00" },
                    "name": "Track",
                    "mbid": "",
                    "loved": "1"
                },
                {
                    "@attr": { "nowplaying": "true" },
                    "artist": { "url": "https://last.fm/artist", "mbid": "", "name": "Artist" },
                    "album": { "mbid": "", "#text": "Album" },
                    "streamable": "0",
                    "date": { "uts": "1609502500", "#text": "1 Jan 2021, 12:01" },
                    "name": "Now Playing",
                    "mbid": "mbid-2",
                    "loved": "0"
                }
            ]
        }
    }))
    .unwrap()
}

#[test]
fn recent_tracks_dto_maps_to_scrobbles() {
    let response = recent_tracks_response();
    let payload = match response {
        ApiResponse::Success(payload) => payload,
        ApiResponse::Failure(error) => panic!("unexpected failure: {}", error.message),
    };

    assert_eq!(payload.recent_tracks.attr.total_pages(), 1);
    assert_eq!(payload.recent_tracks.tracks.len(), 2);

    let track = &payload.recent_tracks.tracks[0];
    assert!(track.loved());
    assert!(!track.now_playing());
    assert!(payload.recent_tracks.tracks[1].now_playing());

    let scrobble = scrobble_from_track_in_time_zone(track, &TimeZone::UTC).unwrap();
    assert_eq!(scrobble.title, "Track");
    assert_eq!(scrobble.artist, "Artist");
    assert_eq!(scrobble.album, "Album");
    assert!(scrobble.loved);
    assert_eq!(scrobble.timestamp_utc, 1_609_502_400);
    assert_eq!(scrobble.local_date, date(2021, 1, 1));
    assert_eq!(scrobble.mbid, None);

    let playing = &payload.recent_tracks.tracks[1];
    let scrobble = scrobble_from_track_in_time_zone(playing, &TimeZone::UTC).unwrap();
    assert_eq!(scrobble.mbid.as_deref(), Some("mbid-2"));
    assert!(!scrobble.loved);
}

#[test]
fn recent_tracks_dto_without_date_cannot_map_to_scrobble() {
    let mut track = recent_tracks_response();
    let ApiResponse::Success(payload) = &mut track else {
        panic!("expected success response");
    };
    payload.recent_tracks.tracks[0].date = None;

    let result = scrobble_from_track_in_time_zone(&payload.recent_tracks.tracks[0], &TimeZone::UTC);
    assert!(result.is_err());
}

#[test]
fn user_response_dto_maps_to_user_profile() {
    let response: ApiResponse<UserResponse> = serde_json::from_value(serde_json::json!({
        "user": {
            "playlists": "0",
            "playcount": "1234",
            "gender": "n",
            "name": "alice",
            "subscriber": "0",
            "url": "https://www.last.fm/user/alice",
            "country": "US",
            "registered": { "unixtime": "1" },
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
    assert_eq!(profile.name, "alice");
    assert_eq!(profile.play_count, 1234);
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
