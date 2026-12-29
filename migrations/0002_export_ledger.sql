CREATE TABLE export_runs (
    id INTEGER PRIMARY KEY,
    destination TEXT NOT NULL CHECK (length(trim(destination)) > 0),
    destination_account TEXT NOT NULL CHECK (length(trim(destination_account)) > 0),
    mode TEXT NOT NULL CHECK (mode IN ('full', 'incremental')),
    requested_from INTEGER CHECK (requested_from IS NULL OR requested_from >= 0),
    requested_to INTEGER CHECK (requested_to IS NULL OR requested_to >= 0),
    status TEXT NOT NULL CHECK (status IN ('running', 'succeeded', 'partial', 'failed')),
    started_at INTEGER NOT NULL CHECK (started_at >= 0),
    finished_at INTEGER,
    items_seen INTEGER NOT NULL DEFAULT 0 CHECK (items_seen >= 0),
    items_sent INTEGER NOT NULL DEFAULT 0 CHECK (items_sent >= 0),
    items_skipped INTEGER NOT NULL DEFAULT 0 CHECK (items_skipped >= 0),
    items_failed INTEGER NOT NULL DEFAULT 0 CHECK (items_failed >= 0),
    app_version TEXT,
    error_code TEXT,
    CHECK (requested_to IS NULL OR requested_from IS NULL OR requested_to >= requested_from),
    CHECK (finished_at IS NULL OR finished_at >= started_at),
    CHECK (
        (status = 'running' AND finished_at IS NULL)
        OR (status <> 'running' AND finished_at IS NOT NULL)
    ),
    CHECK (status <> 'succeeded' OR error_code IS NULL),
    CHECK (status <> 'failed' OR error_code IS NOT NULL),
    CHECK (items_sent + items_failed + items_skipped <= items_seen)
) STRICT;

CREATE INDEX export_runs_destination_started_idx ON export_runs (destination, started_at);

CREATE TABLE export_items (
    id INTEGER PRIMARY KEY,
    destination TEXT NOT NULL CHECK (length(trim(destination)) > 0),
    destination_account TEXT NOT NULL CHECK (length(trim(destination_account)) > 0),
    source_scrobble_id INTEGER NOT NULL REFERENCES scrobbles (id) ON DELETE CASCADE,
    status TEXT NOT NULL CHECK (status IN ('pending', 'sent', 'failed')),
    remote_key TEXT,
    payload_version INTEGER NOT NULL DEFAULT 1 CHECK (payload_version >= 0),
    attempts INTEGER NOT NULL DEFAULT 0 CHECK (attempts >= 0),
    last_error_code TEXT,
    last_run_id INTEGER REFERENCES export_runs (id) ON DELETE SET NULL,
    updated_at INTEGER NOT NULL CHECK (updated_at >= 0),
    sent_at INTEGER CHECK (sent_at IS NULL OR sent_at >= 0),
    CHECK (status <> 'sent' OR sent_at IS NOT NULL),
    UNIQUE (destination, destination_account, source_scrobble_id)
) STRICT;

CREATE INDEX export_items_destination_status_idx
    ON export_items (destination, destination_account, status);
