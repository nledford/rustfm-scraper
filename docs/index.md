# rustfm-scraper

*rustfm-scraper* is a command-line application and Rust library that downloads your listening history from Last.fm and stores it locally as CSV, JSON, or normalized SQLite. It can also export SQLite history to Koito and teal.fm (ATProto).

## Quick start

```sh
cargo install rustfm-scraper
# or: brew tap nledford/rustfm-scraper && brew install rustfm-scraper
rustfm-scraper fetch
rustfm-scraper stats
rustfm-scraper export koito
rustfm-scraper export teal --did did:plc:example --yes
rustfm-scraper update --check
rustfm-scraper update
```

The first run prompts for a Last.fm API key, default username, and storage format. Configuration is saved to the platform config directory; data is stored under the platform data directory (`rustfm_scraper/`) unless `RUSTFM_DATA_DIR` overrides it.

## Documentation

- [Architecture](ARCHITECTURE.md) — hexagonal module layout and dependency rules
- [Schema](SCHEMA.md) — SQLite schema and migration policy
- [Exporting](EXPORT.md) — Koito and teal.fm destinations, credentials, and ledger semantics
- [Invariants](INVARIANTS.md) — correctness rules changes must preserve
- [Testing](TESTING.md) — test layers, fixtures, property tests, and CI
- [Releasing](RELEASING.md) — SemVer, release-plz, artifacts, containers, and rollback
- [Glossary](GLOSSARY.md) — shared domain language

Source, issues, and releases: [github.com/nledford/rustfm-scraper](https://github.com/nledford/rustfm-scraper).
