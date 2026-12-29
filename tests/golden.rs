use serde_json::Value;

fn fixture(name: &str) -> Value {
    let text = match name {
        "koito_v1_import.json" => include_str!("fixtures/koito_v1_import.json"),
        "koito_v1_schema.json" => include_str!("fixtures/koito_v1_schema.json"),
        "teal_play_record.json" => include_str!("fixtures/teal_play_record.json"),
        "fm.teal.feed.play.lexicon.json" => {
            include_str!("fixtures/fm.teal.feed.play.lexicon.json")
        }
        _ => panic!("unknown fixture {name}"),
    };
    serde_json::from_str(text).expect("fixture must be valid JSON")
}

#[test]
fn koito_golden_fixture_matches_pinned_schema() {
    let payload = fixture("koito_v1_import.json");
    let schema = fixture("koito_v1_schema.json");
    for field in schema["required_top_level"].as_array().unwrap() {
        let field = field.as_str().unwrap();
        assert!(
            payload.get(field).is_some(),
            "missing Koito top-level {field}"
        );
    }
    let listen = &payload["listens"][0];
    for field in schema["listen_required"].as_array().unwrap() {
        let field = field.as_str().unwrap();
        assert!(listen.get(field).is_some(), "missing Koito listen {field}");
    }
    for (section, key) in [
        ("track", "track_required"),
        ("album", "album_required"),
        ("artists", "artist_required"),
    ] {
        let object = if section == "artists" {
            &listen["artists"][0]
        } else {
            &listen[section]
        };
        for field in schema[key].as_array().unwrap() {
            let field = field.as_str().unwrap();
            assert!(
                object.get(field).is_some(),
                "missing Koito {section} field {field}"
            );
        }
    }
    assert_eq!(listen["track"]["aliases"][0]["is_primary"], true);
}

#[test]
fn teal_golden_fixture_matches_pinned_lexicon() {
    let request = fixture("teal_play_record.json");
    let lexicon = fixture("fm.teal.feed.play.lexicon.json");
    let record = &request["record"];
    let required = lexicon["defs"]["main"]["record"]["required"]
        .as_array()
        .expect("lexicon required list");
    for field in required {
        let field = field.as_str().unwrap();
        assert!(
            record.get(field).is_some(),
            "missing teal required field {field}"
        );
    }
    let properties = lexicon["defs"]["main"]["record"]["properties"]
        .as_object()
        .expect("lexicon properties");
    for field in [
        "trackName",
        "recordingMbId",
        "releaseMbId",
        "playedTime",
        "artists",
    ] {
        assert!(
            properties.contains_key(field),
            "lexicon changed field {field}"
        );
    }
    assert!(
        record["recordingMbId"]
            .as_str()
            .unwrap()
            .starts_with("mbid:")
    );
    assert!(record["releaseMbId"].as_str().unwrap().starts_with("mbid:"));
    assert!(
        record["artists"][0]["artistMbId"]
            .as_str()
            .unwrap()
            .starts_with("mbid:")
    );
    assert_eq!(request["collection"], "fm.teal.feed.play");
    let rkey = request["rkey"].as_str().unwrap();
    assert_eq!(rkey.len(), 13);
    assert!("234567abcdefghij".contains(rkey.chars().next().unwrap()));
}
