# Architecture

`rustfm-scraper` is moving to **Hexagonal Architecture (Ports & Adapters)** with a **Clean Architecture dependency rule** and a small **DDD-lite / functional core**. It remains a single crate with strict module boundaries.

## Migration status

The migration is in progress (parent issue #5). The pure domain core now exists under `src/domain`; the application ports/use cases, infrastructure adapters, CLI presentation, and migration runner are being extracted incrementally.

## Target layering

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
infrastructure / adapters    (Last.fm HTTP, CSV, JSON, SQLite, config, filesystem, clock, terminal)
```

### Dependency rule

- `domain` depends on nothing from the other layers. It performs no I/O and does not use HTTP, SQL, file formats, serde DTOs, clap, Tokio, or the ambient clock.
- `application` depends on `domain` and defines the port traits it needs.
- `infrastructure` depends inward and implements ports.
- `cli` depends on application use cases and presentation types.
- `main` is the composition root: it parses arguments, loads configuration, constructs adapters, and invokes use cases.
- Adapters never depend on one another.

## Planned modules

| Module | Responsibility |
|---|---|
| `domain` | `Scrobble`, `History`, `Stats`, `UserProfile`, time and history-window rules, domain errors |
| `application` | `FetchHistory`, `CalculateStats`, config workflow, and ports (`MusicSource`, `ScrobbleStore`, `ConfigStore`, `Clock`, reporter/presenter) |
| `infrastructure::lastfm` | HTTP client, Last.fm DTOs and `ApiResponse`, retry/backoff, DTO-to-domain mapping |
| `infrastructure::storage` | CSV, JSON, and SQLite adapters, `StorageFormat` factory, SQLite migrations |
| `infrastructure::config` | Config file persistence |
| `infrastructure::clock` | System clock and local time zone |
| `cli` | clap command/args definitions, prompts, output formatting, progress reporting |

## Current module map

| Path | Current responsibility |
|---|---|
| `src/domain/` | Pure scrobble, history, statistics, user profile, time, and fetch-window types/rules |
| `src/app/` | Clap command definitions plus transitional fetch/stats orchestration and output |
| `src/config.rs` | Config schema, file I/O, prompts, and database initialization (to be split) |
| `src/data/` | CSV/JSON/SQLite adapters; `data::record` holds serde persistence records |
| `src/application/` | Port traits (`MusicSource`, `ScrobbleStore`, `Clock`) and use cases |
| `src/infrastructure/lastfm/` | Last.fm HTTP client, wire DTOs, retries, and DTO-to-domain mapping behind `MusicSource` |
| `src/utils.rs` | Locale and current-time helpers |

## Storage behavior

- Configuration lives at `dirs::config_dir()/rustfm_scraper/config.json`.
- Scrobbles live in the current working directory as `<username>.csv`, `<username>.json`, or `<username>.db` (paths are planned to become injectable).
- `timestamp_utc` is the canonical instant. `datetime_local` is serialized as RFC 3339 with offset using the system time zone.
- Existing CSV/JSON files without `mbid` remain readable; missing MBIDs become `None`.
- SQLite migrations are embedded in the binary; no `sqlx` CLI or `DATABASE_URL` is required.

## Related documents

- [Glossary](GLOSSARY.md) — ubiquitous language
- [Invariants](INVARIANTS.md) — rules changes must preserve
- [AGENTS.md](../AGENTS.md) — workflow and coding guidance
