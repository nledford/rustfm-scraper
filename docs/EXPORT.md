# Outbound history export

`rustfm-scraper` can export the saved SQLite listening history to external sites and apps. The local database remains the source of truth; export is one-way and never imports changes back.

## Supported destinations

| Destination | Transport | Account/credential requirements | Notes |
|---|---|---|---|
| `koito` | Koito v1 JSON import file | None for file output | Default transport; produces files for Koito's `config/import` directory. |
| `koito --api-url <url>` | Koito ListenBrainz-compatible API | `RUSTFM_KOITO_API_KEY` | Uses `POST /apis/listenbrainz/1/submit-listens` with `listen_type: "import"`. |
| `teal` | ATProto PDS `com.atproto.repo.putRecord` | Browser OAuth via OS keyring by default; `RUSTFM_TEAL_ACCESS_TOKEN` overrides for CI/automation; `RUSTFM_TEAL_DID`/`RUSTFM_TEAL_PDS` or `--did`/`--pds-url` supply identity hints | Writes public `fm.teal.feed.play` records. `--yes` is required to publish. |

Export currently requires the SQLite storage format (`config update`, select SQLite). CSV and JSON history files remain portable exports, but do not have the export ledger.

## Commands

```sh
rustfm-scraper export koito
rustfm-scraper export koito --output-dir ./koito-import
rustfm-scraper export koito --api-url https://koito.example
rustfm-scraper export teal --did did:plc:example --pds-url https://pds.example --yes

# Shared options
rustfm-scraper export koito --from 1609459200 --to 1640995200
rustfm-scraper export koito --dry-run
rustfm-scraper export koito --fresh
```

- `--from` and `--to` are UTC Unix timestamps, inclusive.
- `--dry-run` plans the export without writing destination files, making remote calls, or creating a ledger run.
- `--fresh` resets completed-item state for the destination/account before exporting again.
- `--yes` confirms public teal.fm writes. It is not needed with `--dry-run`.

## Koito file export

By default, Koito files are written to `<data-dir>/exports/koito/`. Each batch is an atomic, private (`0600`) file named `koito_export_<run-id>_<batch>.json`. Koito file exports use a path-independent ledger key (`default`) so moving the data directory or backup preserves resume state; pass `--fresh` to re-export completed items. `--output-dir` and `--api-url` are mutually exclusive. The file contains:

- `version: "1"`
- `exported_at` (UTC RFC3339)
- `user` (the configured Last.fm profile name)
- `listens` entries with `listened_at`, `client`, `track`, `album`, and `artists`

Copy the generated files into Koito's `config/import` directory and restart Koito. Koito detects files whose name contains `koito`. Its import time-window configuration may skip records outside the configured range.

Koito's schema requires an album for each listen. When the local scrobble has no album, the exporter uses the documented placeholder `Unknown Album`. Local history does not currently store track duration, so `track.duration` is exported as `0`; Koito can fill duration after future API scrobbles. Image URLs and `loved` state are not exported.

## Koito API export

Set `RUSTFM_KOITO_API_KEY` and pass `--api-url`. Requests use `Authorization: Token <key>` and `listen_type: "import"` with at most 1000 listens per request. The adapter retries HTTP 429 and 5xx responses with bounded backoff honoring `Retry-After`, treats authentication/validation failures as fatal, and redacts the key from errors. Koito's listen insert uses `INSERT OR IGNORE` on `(track_id, listened_at)`, providing duplicate protection in addition to the local ledger.

## teal.fm export

teal.fm plays are ATProto records in `fm.teal.feed.play`. The exporter maps:

| Local field | teal.fm field |
|---|---|
| title | `trackName` |
| track MBID | `recordingMbId` (`mbid:<uuid>`) |
| album | `releaseName` |
| album MBID | `releaseMbId` (`mbid:<uuid>`) |
| artist | `artists[].artistName` and optional `artists[].artistMbId` (`mbid:<uuid>`) |
| UTC timestamp | `playedTime` (UTC RFC3339) |
| track URL | `originUri` when present |
| constant | `musicServiceUri: "https://www.last.fm/"`, `submissionClientAgent: "rustfm-scraper/<version>"` |

Each record uses `com.atproto.repo.putRecord` (create-or-update), with at most 200 records per adapter batch. Record keys are deterministic, collision-resistant, TID-shaped keys derived from the scrobble identity so retries and resumes are idempotent. Missing optional fields are omitted; images, `loved`, ISRC, and fabricated duration/multi-artist values are not sent. The adapter does not write legacy `fm.teal.alpha.*` records.

The `fm.teal.feed.play` lexicon is currently marked unreleased and subject to change; validate published records against the pinned lexicon fixtures when updating.

**Credentials:** interactive runs use ATProto OAuth with a PKCE loopback flow and the minimal `atproto repo:fm.teal.feed.play?action=create` scope. Pass `--did` or set `RUSTFM_TEAL_DID` as the login hint; the first non-dry-run export opens the browser and stores the DPoP-bound session in the OS keyring. No access token, refresh token, or DPoP key is written to SQLite, config files, or logs. Use `export teal --logout` to revoke and remove the stored session.

For non-interactive/CI use, set `RUSTFM_TEAL_ACCESS_TOKEN` (plus DID/PDS as above); environment credentials take precedence over OAuth and are read through the `CredentialStore` port. If the OS keyring is unavailable, OAuth fails clearly instead of falling back to plaintext storage.

ATProto records are public. The CLI requires `--yes` for a non-dry-run teal.fm export.

## Ledger, resume, and idempotency

SQLite migration `0002_export_ledger.sql` adds:

- `export_runs`: destination, non-secret account key, requested window, status, timestamps, counts, app version, and error code.
- `export_items`: one row per destination/account/source scrobble with status (`pending`/`sent`/`failed`), attempts, last error, run reference, and sent timestamp.

Completed (`sent`) items are skipped on later runs unless `--fresh` is used. A batch is recorded only after the destination acknowledges it. Delivery is at least once with destination-side idempotency: Koito's insert conflict rules and teal.fm's `putRecord` plus deterministic record keys prevent duplicates after a crash between remote acceptance and local checkpoint commit. The teal.fm remote record key is stored in the ledger.

## Limitations and extension points

- Export requires SQLite history and its ledger; CSV/JSON remain versioned history exports.
- Local history does not store duration, ISRC, multiple artists, album artist, images, or historical loved state. Those fields are omitted rather than fabricated.
- Koito file import is a manual copy/restart workflow; the API transport is available for direct delivery.
- teal.fm OAuth login and OS keyring storage are implemented; environment credentials remain supported for automation and tests.
- New destinations implement the `Destination` port in `src/infrastructure/destinations/` and must not write SQL, print output, or mutate the ledger directly.
