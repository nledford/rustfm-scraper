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
