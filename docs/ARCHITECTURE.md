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
| `application` | `FetchHistory`, `CalculateStats`, config schema, and ports (`MusicSource`, `ScrobbleStore`, `ConfigStore`, `Clock`, `Reporter`) |
| `infrastructure::lastfm` | HTTP client, Last.fm DTOs and `ApiResponse`, retry/backoff, DTO-to-domain mapping |
| `infrastructure::storage` | CSV, JSON, and SQLite adapters, `StorageFormat` factory, persistence records, SQLite migrations |
| `infrastructure::config` | Config file persistence and platform config path |
| `infrastructure::clock` | System UTC clock |
| `cli` | clap command/args definitions, prompts, output formatting, `ConsoleReporter` |

## Storage behavior

- Configuration lives at `dirs::config_dir()/rustfm_scraper/config.json`.
- Scrobbles live in the working directory passed to the storage adapters as `<username>.csv`, `<username>.json`, or `<username>.db`.
- `timestamp_utc` is the canonical instant. `datetime_local` is serialized as RFC 3339 with offset using the system time zone.
- Existing CSV/JSON files without `mbid` remain readable; missing MBIDs become `None`.
- SQLite migrations are embedded in the binary; no `sqlx` CLI or `DATABASE_URL` is required. Legacy databases are baselined by schema state and upgraded in place.
- `RUSTFM_API_URL` overrides the Last.fm API base URL for offline tests; unset in production.

The target fresh single-user schema (single-account database, normalized catalog, UTC-only events, provenance, and fresh migration plan) is specified in [SCHEMA.md](SCHEMA.md). Implementation is tracked under #61 and its subissues; until those land, the storage behavior above describes the current implementation.

## Related documents

- [Glossary](GLOSSARY.md) — ubiquitous language
- [Invariants](INVARIANTS.md) — rules changes must preserve
- [AGENTS.md](../AGENTS.md) — workflow and coding guidance
