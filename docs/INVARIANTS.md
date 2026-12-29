# Invariants

These rules are non-negotiable. A change that touches one updates the test that proves it and the document if the rule changes.

| ID | Invariant | Enforced by |
|---|---|---|
| I1 | `History` is ordered newest-first by `timestamp_utc` and contains no duplicate scrobbles. | `tests/domain.rs`, `domain::History` |
| I2 | `timestamp_utc` is the canonical instant. `local_date` is derived from the system time zone; `datetime_local` is serialized as RFC 3339 with offset. | `tests/domain.rs`, `tests/mbid.rs`, `tests/acceptance.rs` |
| I3 | Fetch-window precedence is: current day, then newest saved scrobble (+9 seconds overlap), then supplied database timestamp, then explicit `from`. | `tests/domain.rs`, `tests/fetch_history.rs`, `domain::window` |
| I4 | Existing CSV and JSON files remain readable, including older files without `mbid`; missing MBIDs deserialize as `None`. | `tests/mbid.rs`, `tests/storage_contract.rs`, `features/cli/config_and_stats.feature` |
| I5 | Opening an existing SQLite database migrates it in place without losing rows, and repeated opens do not fail. | `tests/mbid.rs`, `tests/migrations.rs` |
| I6 | The domain layer has no I/O, HTTP, SQL, serde DTO, clap, Tokio, or ambient clock dependencies. | `tests/architecture.rs` |
| I7 | The Last.fm API key is not printed by `config print` unless the owner explicitly passes `-f`/full configuration. | `features/cli/config_and_stats.feature` |
| I8 | External input (API responses, saved files, CLI arguments, config) is parsed and validated; invalid input returns an error instead of panicking. | `tests/architecture.rs`, `tests/storage_contract.rs`, adapter tests |

## Storage and data

- Never commit `config.json`, API keys, real scrobble files, or `.db` files.
- A migration or storage change must preserve existing user data; when a format change is unavoidable, add a migration and test the old format.
- SQLite setup must remain self-contained: no `sqlx` CLI or `DATABASE_URL` requirement.

## Change rule

A behavior change starts with a failing test or Given/When/Then scenario. A change touching an invariant above adds or updates its proof in the same pull request.
