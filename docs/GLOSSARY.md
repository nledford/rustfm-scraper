# Glossary

Terms used consistently in code, tests, scenarios, issues, and documentation. Add a term here before introducing it in code.

| Term | Meaning |
|---|---|
| **Scrobble** | One validated listening event: track title, artist, optional album, optional track/artist/album MBIDs and URLs, optional current loved observation, UTC timestamp, source, and first-fetch timestamp. Owned by `domain::Scrobble`. |
| **History** | The ordered, deduplicated collection of a user's scrobbles, newest first, deduplicated by `ScrobbleIdentity`. Owned by `domain::History`. |
| **Track identity** | `TrackIdentity`: MBID when present, otherwise normalized artist/album/title fallback keys. Pure domain identity, never a SQLite row ID. |
| **Scrobble identity** | `ScrobbleIdentity`: track identity plus UTC timestamp. Used by `History` and as the storage uniqueness backstop. |
| **Catalog** | Normalized artists, albums, and tracks stored by the SQLite adapter with MBID-first identity and latest-observed metadata. |
| **Catalog merge** | Transactional merge of colliding catalog rows when an MBID arrives or an explicit identity conflict is resolved; recorded in `catalog_merges`. |
| **Profile** | Singleton Last.fm account metadata in SQLite: Last.fm ID, username, optional profile URL/registered time, last play count, and observation timestamps. |
| **Fetch run** | One fetch attempt recorded with source, requested window, page metadata, counts, status, app version, and optional error code. |
| **Track** | A Last.fm API track payload before mapping to a `Scrobble`; a wire DTO, not a domain type. |
| **User profile** | The Last.fm account facts mapped into `domain::UserProfile`: Last.fm ID, username, play count, optional profile URL/registered time. |
| **Play count** | The total number of scrobbles Last.fm reports for a user. |
| **Storage format** | How scrobbles are persisted: CSV, JSON, or SQLite. |
| **Saved file** | Persisted data under the data directory: `rustfm-scraper.db`, `rustfm-scraper.csv`, or `rustfm-scraper.json`. |
| **Fetch** | The use case that retrieves recent tracks from Last.fm and merges them into the user's history. |
| **History window** | The timestamp range used for a fetch: current UTC day, since the most recent saved/database scrobble, or an explicit `from`/`to` range. |
| **Current day** | The fetch mode that starts at the beginning of the current UTC day. |
| **MBID** | A MusicBrainz identifier (canonical lowercase UUID). Track, artist, and album MBIDs are optional; empty values become `None`, invalid non-empty values are rejected. |
| **UTC timestamp** | The canonical instant of a scrobble, stored as Unix seconds (`timestamp_utc`). |
| **Local date** | A calendar date derived from a UTC timestamp through the injected `Calendar`/timezone port for statistics and presentation; never persisted. |
| **Export schema** | Versioned CSV/JSON projection of scrobbles; current version is 1, with explicit version validation and no legacy compatibility. |
| **Stats** | Derived statistics over a history: daily/weekly/monthly/yearly averages and the best month. |
| **Best month** | The month-year label with the most scrobbles, formatted as `Month-YYYY`. |
| **Now playing** | A Last.fm track without a scrobble date that is currently playing; it is removed before saving. |
| **Bounded context** | A part of the domain with its own language and rules. For this application: history/fetch, statistics, configuration, and outbound export. |
| **Portable listen** | Destination-neutral export projection of a scrobble with UTC timestamp, display metadata, optional MBIDs/URLs, and provenance. Owned by `application::export::PortableListen`. |
| **Destination** | An external site/app receipt for outbound history, such as Koito or teal.fm; implemented by an infrastructure adapter behind the `Destination` port. |
| **Export run** | One outbound export attempt recorded in `export_runs` with destination/account, window, status, counts, timestamps, and error code. |
| **Export item** | Ledger row in `export_items` tracking whether one source scrobble was sent or failed for a destination/account. |
| **Export ledger** | Durable SQLite checkpoint (`export_runs`/`export_items`) used for resume and duplicate prevention; never contains destination secrets. |
| **Dry run** | Export planning mode that reports selected/planned/skipped counts without destination writes, remote calls, or ledger mutation. |
