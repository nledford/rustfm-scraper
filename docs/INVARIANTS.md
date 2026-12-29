# Invariants

These rules are non-negotiable. A change that touches one updates the test that proves it and the document if the rule changes.

| ID | Invariant | Enforced by |
|---|---|---|
| I1 | `History` is ordered newest-first by `timestamp_utc` and deduplicated by pure-domain `ScrobbleIdentity`, never by local dates or display-field hashes. | `tests/domain.rs`, `tests/catalog.rs`, `domain::History` |
| I2 | `timestamp_utc` is the canonical instant. Local dates are derived through the injected `Calendar`/timezone port; no local date or local datetime is persisted. | `tests/domain.rs`, `tests/mbid.rs`, `tests/export.rs` |
| I3 | Fetch-window precedence is: current day, then newest saved scrobble (+9 seconds overlap), then supplied database timestamp, then explicit `from`. | `tests/domain.rs`, `tests/fetch_history.rs`, `domain::window` |
| I4 | CSV/JSON exports use schema version 1 with explicit version validation; legacy files and legacy SQLite schemas are not supported. | `tests/mbid.rs`, `tests/hardening.rs`, `features/cli/config_and_stats.feature` |
| I5 | SQLite uses the fresh initial migration and normalized catalog schema; repeated opens are idempotent and legacy baselining is absent. | `tests/migrations.rs`, `tests/catalog.rs` |
| I6 | The domain layer has no I/O, HTTP, SQL, serde DTO, clap, Tokio, or ambient clock/timezone dependencies. | `tests/architecture.rs` |
| I7 | The Last.fm API key is not printed by `config print` unless the owner explicitly passes `-f`/full configuration. | `features/cli/config_and_stats.feature` |
| I8 | External input (API responses, saved files, CLI arguments, config) is parsed and validated; invalid input returns an error instead of panicking. | `tests/domain.rs`, `tests/mbid.rs`, `tests/hardening.rs`, `tests/lastfm.rs`, adapter tests |
| I9 | One SQLite database represents one Last.fm account; a mismatched `user.id` refuses writes, while same-ID username changes update the singleton profile. | `tests/migrations.rs` |
| I10 | Catalog identity is MBID-first with normalized fallback lookup; MBID arrival merges colliding MBID-less rows transactionally and audits the merge. | `tests/catalog.rs` |
| I11 | Scrobbles are immutable events; append is incremental and transactional, preserving duplicate protection `(track_id, scrobbled_at)` and first-observation provenance. | `tests/migrations.rs`, `tests/catalog.rs`, `tests/fetch_history.rs` |
| I12 | Export is one-way; local SQLite remains authoritative. Completed export items are skipped on resume unless `--fresh`; a successful batch is acknowledged only after destination acceptance; dry-run performs no destination or ledger writes. | `tests/export.rs`, `tests/export_engine.rs`, `features/cli/export.feature`, `application::export` |
| I13 | Destination secrets are never stored in SQLite, history exports, or logs; destination adapters own transport/mapping, while the application owns selection, ledger state, and reporting. | `tests/export.rs`, `tests/architecture.rs` (destination adapter checks), `infrastructure::destinations` |
| I14 | Catalog merges preserve sent/failed export ledger state for the surviving scrobble; deleting a merged-away scrobble must not cause a completed export to be repeated. | `tests/export.rs` (`catalog_merge_preserves_sent_export_ledger_state`), `merge_track` |
| I15 | teal.fm record keys are valid deterministic 13-character TID-shaped keys and publication uses idempotent `putRecord` so retries/resumes do not duplicate records. | `tests/export.rs`, `tests/golden.rs`, `infrastructure::destinations::teal` property test |
| I16 | New releases are cut only by merging a release-plz release PR on `main`; `release-plz` is the sole creator of version tags/GitHub Releases and triggers the artifact workflow via `workflow_dispatch`. Manual tag pushes do not publish artifacts. | `.github/workflows/release-plz.yml`, `.github/workflows/release.yml`, `release-plz.toml`, `docs/RELEASING.md` |

## Storage and data

- Never commit `config.json`, API keys, real scrobble files, or `.db` files.
- A migration or storage change must preserve existing user data; fresh-schema migrations are tracked by SQLx and tested for idempotence and constraints.
- SQLite setup must remain self-contained: no `sqlx` CLI or `DATABASE_URL` requirement.
- CSV/JSON are versioned exports, not alternate primary stores; SQLite is the authoritative single-account database.

## Change rule

A behavior change starts with a failing test or Given/When/Then scenario. A change touching an invariant above adds or updates its proof in the same pull request.
