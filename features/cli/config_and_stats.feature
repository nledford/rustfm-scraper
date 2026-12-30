Feature: Inspect configuration and calculate statistics
  The command line reports configuration and statistics without exposing the
  API key unless the owner asks for the full configuration.

  Scenario: Print the configuration without the API key
    Given a saved configuration for "tester" using CSV with API key "secret-key"
    When the owner runs "config print"
    Then the command succeeds
    And the output contains "Default Last.fm username: tester"
    And the output contains "Default storage format: CSV"
    And the output does not contain "secret-key"
    And the output contains "Data provided by Last.fm"

  Scenario: Print the full configuration
    Given a saved configuration for "tester" using CSV with API key "secret-key"
    When the owner runs "config print -f"
    Then the command succeeds
    And the output contains "Current Last.fm API key: secret-key"

  Scenario: Delete the saved configuration
    Given a saved configuration for "tester" using CSV with API key "secret-key"
    When the owner runs "config delete"
    Then the command succeeds
    And the saved configuration file does not exist

  Scenario: Report a missing saved file for statistics
    Given a saved configuration for "tester" using JSON with API key "secret-key"
    When the owner runs "stats"
    Then the command succeeds
    And the output contains "No file for `tester` exists. Stats cannot be calculated."

  Scenario: Report missing saved history for SQLite statistics
    Given a saved configuration for "tester" using Sqlite with API key "secret-key"
    When the owner runs "stats"
    Then the command succeeds
    And the output contains "No saved history in the database for `tester` exists. Stats cannot be calculated."

  Scenario: Calculate statistics from a saved JSON file
    Given a saved configuration for "tester" using JSON with API key "secret-key"
    And a saved scrobbles file "rustfm-scraper.json" with 2 scrobbles in January 2021
    When the owner runs "stats"
    Then the command succeeds
    And the output contains "Best Month: January-2021 (2 scrobbles)"

  Scenario: Calculate statistics from a saved CSV file
    Given a saved configuration for "tester" using CSV with API key "secret-key"
    And a saved CSV scrobbles file "rustfm-scraper.csv" with 2 scrobbles in January 2021
    When the owner runs "stats"
    Then the command succeeds
    And the output contains "Best Month: January-2021 (2 scrobbles)"
