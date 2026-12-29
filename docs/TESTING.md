# Testing strategy

This project uses each testing technique where it provides the strongest signal. Tests are deterministic, offline, isolated from the maintainer's real config/history, and safe to run in parallel.

## Test layers

| Layer | Purpose | Main locations | Command |
|---|---|---|---|
| Unit | Pure domain rules, value validation, normalization, mapping helpers, application branches with fake ports | `tests/domain.rs`, `tests/export_engine.rs`, `tests/fetch_history.rs`, inline module tests | `cargo test --locked` |
| Integration / contract | Real SQLite/filesystem/CLI adapters, migrations/constraints/transactions, mock HTTP/ATProto servers, port behavior | `tests/acceptance.rs`, `tests/export.rs`, `tests/migrations.rs`, `tests/hardening.rs`, `tests/storage_contract.rs`, `tests/contracts.rs` | `cargo test --locked` |
| BDD | User-visible CLI journeys and error contracts in ubiquitous language | `features/cli/*.feature`, `tests/acceptance.rs` | `cargo test --locked --test acceptance` |
| Golden / fixtures | Stable external formats and schema/lexicon contracts | `tests/fixtures/`, `tests/golden.rs`, `tests/export.rs` | `cargo test --locked --test golden` |
| Regression | Previously fixed bugs and invariants | `docs/INVARIANTS.md` and named tests in `tests/` | covered by `just verify` |
| Property-based | Algebraic/invariant properties over generated inputs | `tests/properties.rs`, inline teal key property test | `just test-property` |
| Mutation | Assertion-quality signal on pure domain/application rules | `.cargo/mutants.toml` | `just mutants` |

## Principles

- **Behavior first.** User-visible journeys and error contracts have BDD scenarios; implementation-level tests sit below them. Existing happy paths are not a substitute for failure-path coverage.
- **Ports have contracts.** Ports with behavioral risk or multiple adapters get reusable contract tests plus fakes. Domain behavior is never mocked.
- **Determinism.** Inject clocks/timezones/data directories; use temporary directories and loopback mock servers; never use real credentials or network services. Clear inherited `RUSTFM_*` variables in subprocess tests.
- **Assertions must constrain behavior.** Prefer typed error assertions, state/count checks, and full normalized fixtures over substring or bare `is_err()` checks. No coverage percentage gate.
- **Golden fixtures are external contracts.** Normalize or exclude volatile values (timestamps, run/file names, process IDs, absolute temp paths, progress ordering). Update fixtures intentionally when a destination schema or mapping changes; see `tests/fixtures/README.md`.
- **Regression tests are traceable.** Each fix names the invariant or issue it guards; extend `docs/INVARIANTS.md` rather than maintaining a parallel catalog.
- **Property tests state invariants in prose.** Generators are bounded, failures shrink, and deterministic seeds/regressions are committed. `PROPTEST_CASES` controls the run size; CI uses a small PR set and the scheduled extended workflow uses a larger set.
- **Mutation testing is advisory.** `.cargo/mutants.toml` scopes cargo-mutants to pure domain/application rules and uses focused test targets. Local `just mutants` uses `--in-diff` against `origin/main`; the scheduled nightly GitHub workflow runs the full scoped suite (`just mutants-full`). Surviving mutants are triaged into tests or documented as equivalent/unreachable; no mutation percentage gate.

## CI tiers

- **Required PR gate: `just verify`** — formatting, locked clippy, architecture boundaries, and locked test suite (including BDD).
- **MSRV job** — compiles all targets with the declared Rust 1.101 toolchain.
- **Scheduled extended workflow (`.github/workflows/extended.yml`)** — nightly larger `PROPTEST_CASES` and full scoped `just mutants-full` on a nightly cron or manual dispatch.
- **Nextest caveat:** `cargo-nextest` does not execute the custom cucumber `acceptance` harness (`harness = false`) or doctests. Any future nextest adoption must retain `cargo test --locked --test acceptance` and `cargo test --locked --doc` and assert scenarios ran.
- **Platform coverage:** required CI runs on Linux. macOS path branches and Windows behavior are not currently exercised in required CI; document support expectations before adding platform-specific behavior.

## Fixtures and external schemas

`tests/fixtures/` contains deterministic Koito v1 and teal.fm record fixtures plus pinned external schema/lexicon snapshots. See its README for provenance, volatility normalization, and update rules.

## Adding tests

1. Put pure rules in unit tests under the module or `tests/domain.rs`.
2. Add port/failure cases to `tests/export_engine.rs`, `tests/fetch_history.rs`, or adapter contract tests.
3. Add a BDD scenario for a new user-visible journey or error contract.
4. Add/update a normalized golden fixture when an external wire format changes.
5. Add a property whenever an invariant can be expressed over generated inputs.
6. Update `docs/INVARIANTS.md` when a non-negotiable rule changes or gains a proof.
