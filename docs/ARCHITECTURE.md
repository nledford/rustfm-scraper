# Architecture

`rustfm-scraper` uses **Hexagonal Architecture (Ports & Adapters)** with a **Clean Architecture dependency rule** and a small **DDD-lite / functional core**. It remains a single crate with strict module boundaries.

## Layering

```text
main / composition root
        |
        v
   cli / presentation        (clap, prompts, formatting, progress)
        |
        v
  application / use cases    (orchestration)
        |
        +--------------> ports (traits)
        v
    domain / core            (pure types, invariants, stats)
        ^
        | implements
infrastructure / adapters    (Last.fm HTTP, CSV, JSON, SQLite, config, filesystem, clock)
```

### Dependency rule

- `domain` depends on nothing from the other layers. It performs no I/O and does not use HTTP, SQL, file formats, serde DTOs, clap, Tokio, or the ambient clock.
- `application` depends on `domain` and defines the port traits it needs. Use cases contain no filesystem, HTTP, SQL, or printing.
- `infrastructure` depends inward and implements ports.
- `cli` depends on application use cases and presentation types; it does not construct adapters.
- `main` is the composition root: it parses arguments, loads configuration, constructs adapters, and invokes use cases.
- Adapters never depend on one another.

`tests/architecture.rs` enforces these rules in CI through `just check-boundaries`.

## Modules

| Module | Responsibility |
|---|---|
| `domain` | `Scrobble`, `History`, `Stats`, `UserProfile`, time and history-window rules |
| `application` | `FetchHistory`, `CalculateStats`, `ExportHistory`, config/export models, and ports (`MusicSource`, `ScrobbleStore`, `ExportHistorySource`, `Destination`, `ExportLedger`, `CredentialStore`, `ConfigStore`, `Clock`, `Reporter`) |
| `infrastructure::lastfm` | HTTP client, Last.fm DTOs and `ApiResponse`, retry/backoff, DTO-to-domain mapping |
| `infrastructure::destinations` | Koito file/API and teal.fm ATProto destination adapters |
| `infrastructure::credentials` | Environment credential adapter for destination secrets |
| `infrastructure::storage` | CSV, JSON, and SQLite adapters, `StorageFormat` factory, persistence records, SQLite migrations |
| `infrastructure::config` | Config file persistence and platform config path |
| `infrastructure::clock` | System UTC clock |
| `cli` | clap command/args definitions, prompts, output formatting, `ConsoleReporter` |

## Storage behavior

- Configuration lives at `dirs::config_dir()/rustfm_scraper/config.json`.
- Data lives under `dirs::data_dir()/rustfm_scraper/` by default; `RUSTFM_DATA_DIR` overrides it. The files are `rustfm-scraper.db` (SQLite), `rustfm-scraper.csv`, or `rustfm-scraper.json`. Paths are not derived from usernames or the current working directory.
- SQLite uses the normalized single-account schema in [SCHEMA.md](SCHEMA.md): singleton `profile`, catalog tables, `fetch_runs`, immutable `scrobbles`, and `catalog_merges`. The initial migration is `migrations/0001_initial_schema.sql`; there is no legacy database baselining or compatibility path.
- SQLite migrations are embedded in the binary; no `sqlx` CLI or `DATABASE_URL` is required. The store caches one pool per database and applies migrations once.
- `timestamp_utc` is the canonical instant. Local dates are derived through the `Calendar` port (`RUSTFM_TIMEZONE` overrides the system timezone); they are not persisted.
- CSV and JSON are versioned export projections using export schema version 1 with an explicit schema version and UTC timestamps. Legacy file compatibility is not supported.
- Outbound export requires SQLite and uses migration `0002_export_ledger.sql` for `export_runs` and `export_items`. See [EXPORT.md](EXPORT.md) for destination behavior and ledger semantics. Destination adapters never write SQL or mutate the ledger directly.
- The Last.fm adapter requests `extended=1` and maps artist/album MBIDs, URLs, optional loved state, profile metadata, and provenance into the domain model. The API key is not stored in SQLite.
- `RUSTFM_API_URL` overrides the Last.fm API base URL for offline tests; unset in production.

## Related documents

- [Glossary](GLOSSARY.md) — ubiquitous language
- [Export](EXPORT.md) — outbound destination formats, ledger, and operational limits
- [Invariants](INVARIANTS.md) — rules changes must preserve
- [AGENTS.md](../AGENTS.md) — workflow and coding guidance
