# Glossary

Terms used consistently in code, tests, scenarios, issues, and documentation. Add a term here before introducing it in code.

| Term | Meaning |
|---|---|
| **Scrobble** | One listening event saved by the application: track title, artist, album, loved flag, UTC timestamp, local calendar date, and optional MusicBrainz ID (`mbid`). |
| **History** | The ordered, deduplicated collection of a user's scrobbles, newest first. Owned by `domain::History`. |
| **Track** | A Last.fm API track payload before mapping to a `Scrobble`; a wire DTO, not a domain type. |
| **User profile** | The user facts needed by the application: username and total play count (`domain::UserProfile`). |
| **Play count** | The total number of scrobbles Last.fm reports for a user. |
| **Storage format** | How scrobbles are persisted: CSV, JSON, or SQLite. |
| **Saved file** | A user's persisted scrobbles: `<username>.csv`, `<username>.json`, or `<username>.db`. |
| **Fetch** | The use case that retrieves recent tracks from Last.fm and merges them into the user's history. |
| **History window** | The timestamp range used for a fetch: current UTC day, since the most recent saved/database scrobble, or an explicit `from`/`to` range. |
| **Current day** | The fetch mode that starts at the beginning of the current UTC day. |
| **MBID** | A MusicBrainz identifier. The track MBID is optional; empty Last.fm values are stored as `None`. |
| **UTC timestamp** | The canonical instant of a scrobble, stored as Unix seconds (`timestamp_utc`). |
| **Local date** | The calendar date of a scrobble in the system time zone, used for day/month/year statistics. |
| **Stats** | Derived statistics over a history: daily/weekly/monthly/yearly averages and the best month. |
| **Best month** | The month-year label with the most scrobbles, formatted as `Month-YYYY`. |
| **Now playing** | A Last.fm track without a scrobble date that is currently playing; it is removed before saving. |
| **Bounded context** | A part of the domain with its own language and rules. For this application: history/fetch, statistics, and configuration. |
