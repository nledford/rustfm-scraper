Feature: Fetch listening history
  The command line downloads recent scrobbles from Last.fm and saves them in the
  configured storage format.

  Scenario: Fetch scrobbles to a CSV file
    Given a saved configuration for "tester" using CSV with API key "secret-key"
    And the Last.fm API is available with 2 scrobbles
    When the owner runs "fetch"
    Then the command succeeds
    And the output contains "2 scrobbles saved."
    And the file "rustfm-scraper.csv" exists
    And the file "rustfm-scraper.csv" contains "First"

  Scenario: Fetch scrobbles to a JSON file
    Given a saved configuration for "tester" using JSON with API key "secret-key"
    And the Last.fm API is available with 2 scrobbles
    When the owner runs "fetch"
    Then the command succeeds
    And the output contains "2 scrobbles saved."
    And the file "rustfm-scraper.json" exists
    And the file "rustfm-scraper.json" contains "First"

  Scenario: Fetch scrobbles to a SQLite database
    Given a saved configuration for "tester" using Sqlite with API key "secret-key"
    And the Last.fm API is available with 2 scrobbles
    When the owner runs "fetch"
    Then the command succeeds
    And the output contains "Saving 2 tracks to database..."
    And the output does not contain "to file"
    And the output contains "2 scrobbles saved."
    And the file "rustfm-scraper.db" exists

  Scenario: Fetch with no new tracks
    Given a saved configuration for "tester" using CSV with API key "secret-key"
    And the Last.fm API is available with 0 scrobbles
    When the owner runs "fetch"
    Then the command succeeds
    And the output contains "No new tracks were retrieved from Last.fm"
    And the file "rustfm-scraper.csv" does not exist
