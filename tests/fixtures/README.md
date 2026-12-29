# Export fixtures

Pinned external contract fixtures for golden tests:

- `koito_v1_import.json` — deterministic Koito v1 import payload for the fixed-clock fixture in `tests/export.rs`. Source shape: Koito `internal/export/export.go` (`KoitoExport`, `KoitoListen`, `KoitoTrack`, `KoitoAlbum`, `KoitoArtist`, `Alias`), inspected 2026-12-29.
- `koito_v1_schema.json` — field contract snapshot for Koito v1 import JSON.
- `teal_play_record.json` — deterministic `com.atproto.repo.putRecord` request for one fixture listen, including its deterministic TID rkey.
- `fm.teal.feed.play.lexicon.json` — pinned copy of the teal.fm `fm.teal.feed.play` lexicon, inspected 2026-12-29. The upstream lexicon is marked unreleased and subject to change; update this file and the record fixture together.

Volatile values (`exported_at`, run/file names, absolute temp paths, process IDs, progress text) are fixed by test clocks or excluded from fixtures. Update fixtures intentionally when a destination schema or mapping contract changes; do not regenerate them merely to silence a failing test.
