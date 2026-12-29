# Fresh Single-User Schema Specification

Status: implemented by the fresh initial migration `migrations/0001_initial_schema.sql` and the Phase 1 migration work (#67). Export state is added separately by `migrations/0002_export_ledger.sql`; see [EXPORT.md](EXPORT.md). This document defines the fresh SQLite schema and policy decisions for the single-account application. It intentionally does not define compatibility with legacy `<username>.db`, CSV, JSON, or migration baselining.

## Scope and decisions

| Decision | Resolution | Source |
|---|---|---|
| Account boundary | One application-owned SQLite database represents one Last.fm account. `profile` is a singleton (`id = 1`); scrobbles and fetch runs have no `user_id`. | #62 |
| Account reconciliation | On fetch, compare the fetched Last.fm `user.id` with `profile.lastfm_id`. A mismatch is a typed account error that refuses all writes; same ID/renamed username updates `profile.username`; an empty profile is initialized from the fetched account. | #62 |
| Database location | `dirs::data_dir()/rustfm_scraper/rustfm-scraper.db` by default. Tests and portable backups may inject a different data directory; the database path is never derived from the username or CWD. | #62 |
| Username CLI behavior | `fetch` and `stats` operate on the configured account and do not accept `-u`. To manage another account, use a separate data directory/database (archive or export the first database explicitly); histories are never mixed implicitly. | #62 |
| Canonical storage | SQLite is the authoritative store. CSV and JSON are versioned flat exports/projections; they are not alternate primary stores. | #62, #57 |
| Catalog identity | Internal integer IDs are the storage identity. MBID is the primary external identity; normalized fallback keys are lookup hints for MBID-less rows. Empty Last.fm MBIDs become `NULL`; non-empty MBIDs are canonical lowercase UUIDs. | #63 |
| Metadata updates | Scrobble events are immutable facts referencing stable catalog IDs. Catalog rows hold the latest-observed non-empty metadata; historical name snapshots are not stored initially. | #64 |
| Time | The database stores UTC instants only. Local calendar dates are derived in the application/presentation layer from an injected timezone; `datetime_local` and `local_date` are not persisted. | #44 |
| Scrobble identity | Domain identity is `(TrackIdentity, timestamp_utc)`, where `TrackIdentity` is MBID-first with normalized artist/album/title fallback keys. The database enforces `(track_id, scrobbled_at)` as a backstop. `History` never hashes `local_date` or display fields. | #45 |
| Loved state | `tracks.loved` plus `loved_observed_at` store current track love state observed from Last.fm. `loved` is nullable so “never observed” differs from observed false. Scrobbles do not store historical loved truth. Refresh via `user.getLovedTracks` is optional and not required for the initial schema. | #59 |
| Provenance | Each scrobble records `source`, `fetch_id`, and `fetched_at` (first observation). `fetch_runs` records fetch/report metadata. Raw API payloads and images are never stored. | #57 |
| Profile privacy | `profile` stores only operational/provenance fields: Last.fm user ID, username, profile URL, registered timestamp, last play count, profile fetch timestamp, and update timestamp. Sensitive fields (`realname`, `age`, `gender`, `country`, `subscriber`) are excluded unless explicitly approved later. The API key remains in config/keyring, never in SQLite. | #57 |
| Views | No SQL views are created initially. Analytics that need local calendar dates are parameterized application queries or domain calculations using the injected timezone. | #44, #47 |

SQLite requirements: enable `PRAGMA foreign_keys = ON` on every connection, use WAL mode and a bounded busy timeout (currently 30 seconds), and use `STRICT` tables. The bundled `libsqlite3-sys` 0.38.x bundles SQLite >= 3.53, which supports `STRICT`; implementation must keep this dependency at SQLite >= 3.37.

Times are Unix timestamps in seconds. Text is UTF-8. Empty optional strings are normalized to `NULL` before persistence. `*_key` columns use Unicode NFKC normalization, case folding/lowercasing, trimmed and collapsed whitespace, and other deterministic normalization owned by the domain/application key function; SQLite `NOCASE` is not sufficient.

MBID normalization is normative: trim whitespace; empty/whitespace-only becomes `NULL`; otherwise require a canonical lowercase 36-character UUID (`8-4-4-4-12` hex). Invalid non-empty MBIDs are rejected as typed input errors before persistence. Database checks enforce non-null MBIDs are 36 characters and lowercase; the domain validator enforces the UUID shape.

## Schema

### `profile`

Singleton account metadata. One row, `id = 1`.

```sql
CREATE TABLE profile (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    lastfm_id TEXT,
    username TEXT NOT NULL CHECK (length(trim(username)) > 0),
    profile_url TEXT,
    registered_at INTEGER CHECK (registered_at IS NULL OR registered_at >= 0),
    last_play_count INTEGER CHECK (last_play_count IS NULL OR last_play_count >= 0),
    profile_fetched_at INTEGER CHECK (profile_fetched_at IS NULL OR profile_fetched_at >= 0),
    updated_at INTEGER NOT NULL CHECK (updated_at >= 0)
) STRICT;
```

Account reconciliation rules:

- No profile row: insert `id = 1` from the fetched profile (`lastfm_id`, current `username`, optional URL/registered time).
- Existing `lastfm_id` matches fetched `user.id`: update mutable operational/profile fields, including a renamed `username`.
- Existing `lastfm_id` differs from fetched `user.id`: return a typed account-mismatch error and perform no profile, catalog, or scrobble writes. The user must use a separate data directory/database.
- Existing `lastfm_id` is `NULL`: only initialize it when the fetched username matches the stored username; otherwise return the same account-mismatch error. This prevents an empty/imported profile from silently switching accounts.

### `artists`

```sql
CREATE TABLE artists (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    mbid TEXT,
    name TEXT NOT NULL CHECK (length(trim(name)) > 0),
    name_key TEXT NOT NULL CHECK (length(name_key) > 0),
    url TEXT,
    first_seen_at INTEGER NOT NULL CHECK (first_seen_at >= 0),
    updated_at INTEGER NOT NULL CHECK (updated_at >= 0),
    CHECK (mbid IS NULL OR (length(mbid) = 36 AND mbid = lower(mbid)))
) STRICT;

CREATE UNIQUE INDEX artists_mbid_key
    ON artists (mbid) WHERE mbid IS NOT NULL;
CREATE UNIQUE INDEX artists_mbidless_name_key
    ON artists (name_key) WHERE mbid IS NULL;
CREATE INDEX artists_name_key_idx ON artists (name_key);
```

### `albums`

Albums belong to an artist context. A track with an empty Last.fm album has `album_id = NULL`; no synthetic `N/A` album is created. `artist_id` is the album's primary/observed artist context; it is not a composite FK with tracks because a compilation/collaboration track may have a different track artist.

```sql
CREATE TABLE albums (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    artist_id INTEGER NOT NULL REFERENCES artists (id) ON DELETE RESTRICT,
    mbid TEXT,
    title TEXT NOT NULL CHECK (length(trim(title)) > 0),
    title_key TEXT NOT NULL CHECK (length(title_key) > 0),
    url TEXT,
    first_seen_at INTEGER NOT NULL CHECK (first_seen_at >= 0),
    updated_at INTEGER NOT NULL CHECK (updated_at >= 0),
    CHECK (mbid IS NULL OR (length(mbid) = 36 AND mbid = lower(mbid)))
) STRICT;

CREATE UNIQUE INDEX albums_mbid_key
    ON albums (mbid) WHERE mbid IS NOT NULL;
CREATE UNIQUE INDEX albums_mbidless_artist_title_key
    ON albums (artist_id, title_key) WHERE mbid IS NULL;
CREATE INDEX albums_artist_id_idx ON albums (artist_id);
CREATE INDEX albums_title_key_idx ON albums (title_key);
```

### `tracks`

Tracks are catalog identity records. `album_id` may be `NULL` when Last.fm has no album. `loved` is nullable so “never observed” is distinct from an observed false value.

```sql
CREATE TABLE tracks (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    artist_id INTEGER NOT NULL REFERENCES artists (id) ON DELETE RESTRICT,
    album_id INTEGER REFERENCES albums (id) ON DELETE RESTRICT,
    mbid TEXT,
    title TEXT NOT NULL CHECK (length(trim(title)) > 0),
    title_key TEXT NOT NULL CHECK (length(title_key) > 0),
    url TEXT,
    loved INTEGER CHECK (loved IS NULL OR loved IN (0, 1)),
    loved_observed_at INTEGER CHECK (loved_observed_at IS NULL OR loved_observed_at >= 0),
    first_seen_at INTEGER NOT NULL CHECK (first_seen_at >= 0),
    updated_at INTEGER NOT NULL CHECK (updated_at >= 0),
    CHECK (mbid IS NULL OR (length(mbid) = 36 AND mbid = lower(mbid))),
    CHECK (
        (loved IS NULL AND loved_observed_at IS NULL)
        OR (loved IS NOT NULL AND loved_observed_at IS NOT NULL)
    )
) STRICT;

CREATE UNIQUE INDEX tracks_mbid_key
    ON tracks (mbid) WHERE mbid IS NOT NULL;
CREATE UNIQUE INDEX tracks_mbidless_with_album_key
    ON tracks (artist_id, album_id, title_key)
    WHERE mbid IS NULL AND album_id IS NOT NULL;
CREATE UNIQUE INDEX tracks_mbidless_without_album_key
    ON tracks (artist_id, title_key)
    WHERE mbid IS NULL AND album_id IS NULL;
CREATE INDEX tracks_artist_id_idx ON tracks (artist_id);
CREATE INDEX tracks_album_id_idx ON tracks (album_id);
CREATE INDEX tracks_title_key_idx ON tracks (title_key);
```

### `fetch_runs`

A fetch run records one Last.fm fetch attempt and its provenance. It is owned by the singleton account; there is no `user_id`. `page_size` is the requested per-page limit (Last.fm maximum 200); `reported_total` and `reported_total_pages` are the values reported by the API for the requested window; `expected_play_count` is the lifetime play count from `profile.last_play_count` at run time.

```sql
CREATE TABLE fetch_runs (
    id INTEGER PRIMARY KEY,
    source TEXT NOT NULL CHECK (source IN ('lastfm', 'import')),
    started_at INTEGER NOT NULL CHECK (started_at >= 0),
    finished_at INTEGER,
    status TEXT NOT NULL CHECK (status IN ('running', 'succeeded', 'failed', 'partial')),
    requested_from INTEGER,
    requested_to INTEGER,
    page_size INTEGER CHECK (page_size IS NULL OR (page_size > 0 AND page_size <= 200)),
    pages_fetched INTEGER NOT NULL DEFAULT 0 CHECK (pages_fetched >= 0),
    reported_total INTEGER CHECK (reported_total IS NULL OR reported_total >= 0),
    reported_total_pages INTEGER CHECK (reported_total_pages IS NULL OR reported_total_pages >= 0),
    expected_play_count INTEGER CHECK (expected_play_count IS NULL OR expected_play_count >= 0),
    tracks_seen INTEGER NOT NULL DEFAULT 0 CHECK (tracks_seen >= 0),
    tracks_added INTEGER NOT NULL DEFAULT 0 CHECK (tracks_added >= 0),
    app_version TEXT,
    error_code TEXT,
    CHECK (finished_at IS NULL OR finished_at >= started_at),
    CHECK (
        (status = 'running' AND finished_at IS NULL)
        OR (status <> 'running' AND finished_at IS NOT NULL)
    ),
    CHECK (status <> 'succeeded' OR error_code IS NULL),
    CHECK (status <> 'failed' OR error_code IS NOT NULL),
    CHECK (tracks_added <= tracks_seen)
) STRICT;

CREATE INDEX fetch_runs_started_at_idx ON fetch_runs (started_at);
```

### `scrobbles`

Immutable listening events. `scrobbled_at` is the UTC scrobble instant. `fetched_at` and `fetch_id` describe the first observation of the event; `source` is provenance. A later fetch of the same event does not create a second row. The only permitted event mutation is repointing `track_id` during a catalog identity merge.

```sql
CREATE TABLE scrobbles (
    id INTEGER PRIMARY KEY,
    track_id INTEGER NOT NULL REFERENCES tracks (id) ON DELETE RESTRICT,
    scrobbled_at INTEGER NOT NULL CHECK (scrobbled_at >= 0),
    source TEXT NOT NULL CHECK (source IN ('lastfm', 'import')),
    fetch_id INTEGER REFERENCES fetch_runs (id) ON DELETE SET NULL,
    fetched_at INTEGER NOT NULL CHECK (fetched_at >= 0),
    UNIQUE (track_id, scrobbled_at)
) STRICT;

CREATE INDEX scrobbles_scrobbled_at_idx ON scrobbles (scrobbled_at);
```

The `UNIQUE (track_id, scrobbled_at)` index also serves lookups by `track_id`. Do not add a redundant single-column track index.

### `catalog_merges`

Audit trail for identity conflicts/merges. It intentionally has no foreign keys to the merged-away rows. Catalog IDs use `AUTOINCREMENT` so a deleted ID is never reused and audit references remain unambiguous.

```sql
CREATE TABLE catalog_merges (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    entity_type TEXT NOT NULL CHECK (entity_type IN ('artist', 'album', 'track')),
    from_id INTEGER NOT NULL,
    to_id INTEGER NOT NULL,
    reason TEXT NOT NULL,
    details TEXT,
    merged_at INTEGER NOT NULL CHECK (merged_at >= 0),
    CHECK (from_id <> to_id)
) STRICT;

CREATE INDEX catalog_merges_entity_idx ON catalog_merges (entity_type, from_id);
```

## Domain identity

The pure domain defines `TrackIdentity` and `ScrobbleIdentity`; it never uses SQLite row IDs:

- `TrackIdentity` = `Mbid(mbid)` when present, otherwise `Fallback { artist_key, album_key: Option<key>, title_key }`.
- `ScrobbleIdentity` = `(TrackIdentity, timestamp_utc)`.
- `History` sorts newest-first and deduplicates by `ScrobbleIdentity`, never by a hash of `local_date` or display strings.
- `MusicSource` returns domain scrobbles with track identity metadata before catalog resolution.
- Storage resolves `TrackIdentity` to `track_id` at the persistence boundary; the SQLite `UNIQUE (track_id, scrobbled_at)` constraint is the storage backstop, not the domain identity.
- Export readers reconstruct the same `TrackIdentity` from MBID/fallback fields and deduplicate/validate identically. CSV/JSON never expose SQLite IDs.

## Catalog identity and merge policy

1. Normalize values before resolution: trim whitespace, treat empty strings as `NULL`, canonicalize MBIDs per the normative rule above, and never store empty MBIDs/URLs. A non-empty known value is never replaced by an empty API value.
2. Resolve an entity by MBID first. If no MBID is present, look for an MBID-less row by the scoped fallback key:
   - artist: `name_key`
   - album: `(artist_id, title_key)`
   - track: `(artist_id, album_id, title_key)`, with separate handling for `album_id IS NULL`
3. Fallback keys are lookup hints, not global identities. An MBID-less entity is not silently attached to an MBID-bearing row merely because display names match. Conflicting MBIDs remain separate rows and require an explicit merge.
4. MBID uniqueness is global (MusicBrainz IDs are global): one artist/album/track row per non-null MBID. Reusing an album or track MBID under another artist context keeps the existing MBID row; `tracks.artist_id` remains the track artist, and `albums.artist_id` remains the album's first/primary context. The resolver must not rewrite album ownership on MBID reuse, and it must record an explicit conflict rather than inventing a duplicate MBID row.
5. When an MBID arrives for an MBID-less row and no target MBID row exists, attach it in the same transaction and update `updated_at`. When both rows exist, merge transactionally using `BEGIN IMMEDIATE`:
   - choose the MBID-bearing row as survivor (`to_id`) when one has an MBID; an explicit merge between two different MBIDs is a conflict error unless a caller-supplied review resolution is recorded;
   - recursively resolve child catalog collisions before repointing: an artist merge merges colliding albums/tracks first, an album merge merges colliding tracks first, and a track merge repoints scrobbles; use the same fallback-key rules and preserve the survivor's non-empty metadata;
   - repoint dependent rows to the surviving `to_id` (albums' `artist_id`, tracks' `artist_id`/`album_id`, scrobbles' `track_id`);
   - collapse exact duplicate scrobbles that conflict on `(track_id, scrobbled_at)`: preserve the row with the earliest `fetched_at`, then the lowest `id`; keep its first-observation `source`/`fetch_id`/`fetched_at` provenance; distinct timestamps are never deleted;
   - delete the obsolete merged-away catalog row only after all dependents are repointed and no `ON DELETE RESTRICT` reference remains;
   - insert a `catalog_merges` audit row with entity type, IDs, reason, optional details (including collapsed duplicate count), and timestamp.
6. Resolution/merge operations are idempotent and transactional. If a fallback-key collision cannot be resolved safely, return a catalog conflict error rather than attaching rows by name.

## Catalog metadata policy

- Scrobble events are immutable listening facts; display-name changes never rewrite scrobbles. Identity repointing during an explicit catalog merge is the only event update and is recorded in `catalog_merges`.
- Catalog rows store the latest-observed non-empty metadata: display name/title, MBID, URL, and `updated_at` for the last observation/update. `first_seen_at` records the initial catalog insertion. MBIDs/URLs are never downgraded to empty.
- Any change to an identity component (`artist_id`, `album_id`, `title_key`, or `name_key`) is transactional. If a fallback-key change collides with an existing MBID-less row (including an MBID-less track gaining or changing an album), apply the merge policy rather than failing with a raw unique-constraint error.
- `tracks.loved`/`loved_observed_at` are updated only when the API explicitly reports a love value: `"1"`/true sets `1`, `"0"`/false sets `0`, and an absent field preserves the existing values. A new track with absent love state keeps both `NULL`.
- Do not create `metadata_observations` or historical name tables in the initial schema. Add an append-only observation/snapshot extension only if a concrete product requirement emerges.

## Time, loved state, and invariants

- Persist only UTC `scrobbled_at`, `fetched_at`, `started_at`, `finished_at`, `first_seen_at`, `updated_at`, and `loved_observed_at` Unix seconds. Never derive a stored date from the host timezone.
- Add an application timezone/calendar port (`TimeZone`/`Calendar`) that maps a UTC timestamp to a local calendar date. The production adapter uses the configured timezone (defaulting to the system timezone captured at startup); tests inject a fixed timezone. `TimeZone::system()` must not be called inside domain, storage, mapping, or stats code.
- `Scrobble` stores the UTC timestamp and track identity; any local calendar date used for statistics/presentation is derived through the timezone port. It is not persisted, not part of identity, and not accepted from storage/export files.
- `Scrobble` is constructed with validation: non-empty artist and title, normalized optional MBID/URL, non-negative UTC timestamp, and no synthetic album string. `History` sorts newest-first and deduplicates by `ScrobbleIdentity`.
- `loved`/`loved_observed_at` are current track-state cache, not historical scrobble truth. Initial fetch requests `extended=1` and maps `loved` as an optional boolean; an absent field leaves both columns unchanged/NULL. A future optional refresh may call `user.getLovedTracks`; historical snapshots would require a new explicit observation table/column.
- The API key is not part of the database. Errors/logs must redact query secrets, and config/database writes use restrictive permissions and atomic replacement where applicable.

## Last.fm field mapping

| Last.fm field | Destination | Decision |
|---|---|---|
| `track.name` | `tracks.title` + `title_key` | Required non-empty; normalized key. |
| `track.artist.name` | `artists.name` + `name_key` | Required non-empty; normalized key. |
| `track.album.#text` | `albums.title` + `title_key`, or `tracks.album_id = NULL` | Empty/absent album is unknown; never synthesize `N/A`. |
| `track.mbid` | `tracks.mbid` | Optional; normalized lowercase UUID; empty → `NULL`; unique partial index. |
| `track.artist.mbid` | `artists.mbid` | Optional; normalized lowercase UUID; previously discarded. |
| `track.album.mbid` | `albums.mbid` | Optional; normalized lowercase UUID; previously discarded. |
| `track.url` | `tracks.url` | Optional; attribution/provenance. |
| `track.artist.url` | `artists.url` | Optional; attribution/provenance. |
| album URL | `albums.url` | Optional column; populated only when a source provides it (future `track.getInfo` enrichment), not required from recent tracks. |
| `date.uts` | `scrobbles.scrobbled_at` | Canonical UTC instant. |
| `date.#text` | not stored | Localized duplicate. |
| `loved` | `tracks.loved` + `tracks.loved_observed_at` | Optional current-state observation; absent preserves existing; not a scrobble field. |
| `nowplaying` | not stored | Filtered before mapping. |
| `streamable`, `image` | not stored | Not needed; images/artwork excluded by API licence. |
| `page` | not persisted | Run progress is represented by `pages_fetched`; pages are not event data. |
| `perPage` | `fetch_runs.page_size` | Requested per-page limit; max 200. |
| `total` | `fetch_runs.reported_total` | API-reported total for the requested window. |
| `totalPages` | `fetch_runs.reported_total_pages` | API-reported page count for the requested window. |
| `user.id` | `profile.lastfm_id` | Account reconciliation key; mismatch refuses writes. |
| `user.name` | `profile.username` | Current account name; database ownership is not keyed by username. |
| `user.url` | `profile.profile_url` | Optional attribution/provenance. |
| `user.registered.unixtime` | `profile.registered_at` | Optional stable account metadata. |
| `user.playcount` | `profile.last_play_count` / `fetch_runs.expected_play_count` | Lifetime account play count snapshot. |
| `user.realname`, `age`, `gender`, `country`, `subscriber` | not stored | Avoid unless explicitly approved for a product feature. |
| raw API JSON / images / audio / wiki / tags / similar data | not stored | Avoid duplication, privacy exposure, and API licence issues. |

Fetch requests must use `extended=1` so artist/album MBIDs, URLs, and love state are available. `loved` parsing must distinguish absent from false; malformed `loved` is an input error rather than silently false.

## CSV and JSON exports

CSV and JSON are fresh versioned export projections, not authoritative stores. The initial export schema version is `1`. No legacy file compatibility is required.

- JSON uses an envelope with top-level `schema_version` (integer `1`) and `scrobbles` array. Every scrobble object has the fields below with explicit JSON types: integer `timestamp_utc`; string `title`/`artist`/`source`/`fetched_at_utc`; nullable string `album`/`track_mbid`/`artist_mbid`/`album_mbid`/`track_url`/`artist_url`/`album_url`/`track_loved_observed_at_utc`; nullable boolean `track_loved`. UTC timestamps are RFC 3339 strings in exports; the database uses Unix seconds.
- CSV uses an explicit header row with the same field names in the same order, with `schema_version` as the first column and value `1` on every row. CSV nulls are empty fields; booleans are `true`/`false`/empty. Header and row field counts must match exactly.
- Export fields: `schema_version`, `timestamp_utc`, `title`, `artist`, `album`, `track_mbid`, `artist_mbid`, `album_mbid`, `track_url`, `artist_url`, `album_url`, `track_loved`, `track_loved_observed_at_utc`, `source`, `fetched_at_utc`.
- `track_loved` and `track_loved_observed_at_utc` are explicitly current track-state cache, not scrobble-time truth; consumers must not interpret them as historical love state.
- Do not export `datetime_local` or `local_date` as canonical data. A presentation layer may render local dates for human display but must not feed them back as stored truth.
- Readers reject missing/malformed `schema_version`, unsupported versions, mixed row versions, malformed JSON/CSV, header/row mismatch, invalid UTC timestamps, invalid MBIDs, and non-boolean/invalid love values with typed errors. Writers always emit the current version.

## Fresh migration plan

1. Replace the legacy migration set and legacy baselining path with a new initial SQLx migration that creates only the tables/indexes above. Remove `scrobbles_local`, `all_dates`, old view SQL, and legacy `<username>.db` baselining code.
2. Use the new database path `dirs::data_dir()/rustfm_scraper/rustfm-scraper.db`; create the directory/file with restrictive permissions. No automatic discovery or migration of old `<username>.db` files.
3. Keep SQLx embedded migrations as the only schema-version authority. No `sqlx` CLI or `DATABASE_URL` requirement. Migrations run once per database/pool, serialized under a transaction/file lock; no destructive `DROP` migration precedes initialization.
4. Implement catalog resolution and scrobble append as transactional operations (`BEGIN IMMEDIATE` for write conflicts). Append inserts only new scrobbles with `UNIQUE (track_id, scrobbled_at)` and `ON CONFLICT DO NOTHING`/equivalent; return added and total counts from SQL. Never rewrite/delete the whole scrobble table.
5. Cache/own the SQLite pool in the store/adapter; close it deterministically on shutdown/error. Keep migration execution out of per-query paths.
6. Add migration and contract tests before enabling writes:
   - fresh migration creates all tables/indexes and is idempotent on repeated open;
   - foreign keys, check constraints, partial unique indexes, and duplicate scrobble behavior;
   - profile singleton initialization, account-ID mismatch refusal, same-ID username rename, and empty-profile bootstrap rules;
   - catalog resolution for MBID, missing/empty/invalid MBID, later MBID discovery, conflict/merge, recursive colliding-child merges, album addition/change fallback-key collisions, FK repointing, scrobble survivor precedence, and audit rows;
   - catalog metadata update, rename, enrichment, no-downgrade of MBID/URL, and absence/presence of loved state;
   - transactional append under concurrent writers, rollback on failure, and added/total counts;
   - UTC-only round trips across timezone changes, injected timezone local-date derivation, empty history behavior, invalid input errors, and export schema-version/header/row validation;
   - removal assertions for legacy views/baselining/destructive DDL.
7. Update `docs/ARCHITECTURE.md`, `docs/GLOSSARY.md`, `docs/INVARIANTS.md`, `README.md`, and user prompts only when the implementation changes user-visible behavior. Until then, this document is the target specification and existing docs describe the current implementation.

## Acceptance criteria for implementation issues

- **#34**: Set-based transactional append with database uniqueness; no full-history `DELETE`/reinsert; concurrent writers cannot lose events; added/total counts come from SQL.
- **#35**: One cached/owned pool per database; migrations run once; connection lifecycle closes cleanly.
- **#38**: No username-derived primary database path; export filenames reject separators/`.`/`..` and remain inside the export directory; casing/representation does not split account storage.
- **#41**: Contract/migration tests cover fresh schema, constraints, account reconciliation, merge/upsert (including colliding children and fallback-key changes), concurrency, rollback, empty states, invalid records, path/security cases, and real SQLite workflows.
- **#56**: Artist/album MBIDs, track/artist URLs, and optional album URL column are persisted with nullable/unique semantics and mapping tests; recent-tracks mapping does not require an album URL.
- **#57**: Provenance/profile/privacy/export-version rules above are implemented; API key never enters SQLite; raw payloads/images/sensitive profile fields remain excluded; export readers reject malformed/mixed-version files.
- **#58**: API fixtures/tests cover optional fields, absent-versus-false love state, pagination validation, rate limits/backoff, URL encoding, secret redaction, and mapping into the fresh fields.
- **#44/#45/#59/#62/#63/#64**: Their decisions are implemented as stated in this document; no legacy compatibility, host-timezone persistence, or domain SQLite IDs are reintroduced.

## Open follow-ups

- Decide whether a future catalog enrichment call should populate album URLs (`track.getInfo`) and whether a user-facing loved refresh command is worth its API cost.
- Decide export retention/purge UX separately from the schema; no automatic TTL is implemented initially.


## Export ledger (0002)

`migrations/0002_export_ledger.sql` adds `export_runs` and `export_items` for outbound destination delivery. These tables are separate from immutable history: `export_runs` records destination/account, requested UTC window, status, timestamps, item counts, app version, and error code; `export_items` records one status per `(destination, destination_account, source_scrobble_id)` with attempts, error code, run reference, and sent timestamp. Deleting a source scrobble cascades to its ledger rows. Destination secrets are never stored in SQLite.
