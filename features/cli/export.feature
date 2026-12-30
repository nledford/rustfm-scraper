Feature: Export listening history to external destinations
  The command line exports the saved SQLite history to external sites and apps,
  with dry-run planning and resumable delivery.

  Scenario: Export SQLite history to a Koito import file
    Given a saved configuration for "tester" using Sqlite with API key "secret-key"
    And the Last.fm API is available with 2 scrobbles
    When the owner runs "fetch"
    Then the command succeeds
    When the owner runs "export koito"
    Then the command succeeds
    And the output contains "Export to Koito import file finished: 2 seen, 2 sent, 0 skipped, 0 failed"
    And the Koito export directory contains 1 Koito file
    And the Koito export contains 2 listens

  Scenario: Plan a Koito export without writing files
    Given a saved configuration for "tester" using Sqlite with API key "secret-key"
    And the Last.fm API is available with 2 scrobbles
    When the owner runs "fetch"
    Then the command succeeds
    When the owner runs "export koito --dry-run"
    Then the command succeeds
    And the output contains "Dry run for Koito import file: 2 seen, 2 planned, 0 already sent, 0 failed"
    And the Koito export directory contains 0 Koito files

  Scenario: Resume a Koito export without resending completed listens
    Given a saved configuration for "tester" using Sqlite with API key "secret-key"
    And the Last.fm API is available with 2 scrobbles
    When the owner runs "fetch"
    Then the command succeeds
    When the owner runs "export koito"
    Then the command succeeds
    When the owner runs "export koito"
    Then the command succeeds
    And the output contains "Export to Koito import file finished: 2 seen, 0 sent, 2 skipped, 0 failed"
    And the Koito export directory contains 1 Koito file

  Scenario: Plan a teal.fm export without publishing
    Given a saved configuration for "tester" using Sqlite with API key "secret-key"
    And the Last.fm API is available with 2 scrobbles
    When the owner runs "fetch"
    Then the command succeeds
    When the owner runs "export teal --did did:plc:test --pds-url http://127.0.0.1:1 --dry-run"
    Then the command succeeds
    And the output contains "Dry run for teal.fm (ATProto): 2 seen, 2 planned, 0 already sent, 0 failed"


  Scenario: Refuse export when storage is not SQLite
    Given a saved configuration for "tester" using JSON with API key "secret-key"
    When the owner runs "export koito"
    Then the command fails
    And the error output contains "export requires SQLite storage"

  Scenario: Require confirmation before public teal.fm export
    Given a saved configuration for "tester" using Sqlite with API key "secret-key"
    And the Last.fm API is available with 2 scrobbles
    When the owner runs "fetch"
    Then the command succeeds
    When the owner runs "export teal --did did:plc:test --pds-url http://127.0.0.1:1"
    Then the command fails
    And the error output contains "teal.fm records are public"

  Scenario: Reject conflicting Koito file and API options
    Given a saved configuration for "tester" using Sqlite with API key "secret-key"
    When the owner runs "export koito --api-url https://koito.example --output-dir ./koito-out"
    Then the command fails
    And the error output contains "cannot be used with"
