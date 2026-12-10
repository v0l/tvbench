pub const CONFIG: &[&str] = &[
    "
CREATE TABLE meta (key TEXT PRIMARY KEY, value TEXT NOT NULL);
CREATE TABLE providers (
    id TEXT PRIMARY KEY,
    position INTEGER NOT NULL,
    kind TEXT NOT NULL,
    enabled INTEGER NOT NULL,
    name TEXT,
    url TEXT,
    path TEXT,
    credentials TEXT
);
CREATE TABLE provider_options (
    provider TEXT NOT NULL REFERENCES providers(id) ON DELETE CASCADE ON UPDATE CASCADE,
    key TEXT NOT NULL,
    value TEXT NOT NULL,
    PRIMARY KEY (provider, key)
);
CREATE TABLE settings (
    key TEXT PRIMARY KEY,
    value TEXT NOT NULL,
    updated_at INTEGER NOT NULL
);
CREATE TABLE secrets (
    reference TEXT PRIMARY KEY,
    secret TEXT NOT NULL,
    updated_at INTEGER NOT NULL
);
CREATE TABLE favourites (
    provider TEXT NOT NULL,
    item TEXT NOT NULL,
    position INTEGER NOT NULL,
    PRIMARY KEY (provider, item)
);
CREATE TABLE overrides (
    scope TEXT NOT NULL,
    item TEXT NOT NULL,
    value TEXT NOT NULL,
    updated_at INTEGER NOT NULL,
    PRIMARY KEY (scope, item)
);
CREATE TABLE setup (key TEXT PRIMARY KEY, value TEXT NOT NULL);
",
];

pub const LIBRARY: &[&str] = &[
    "
CREATE TABLE books (
    provider TEXT PRIMARY KEY,
    tot_offset_minutes INTEGER,
    guide_fetched_at INTEGER NOT NULL DEFAULT 0,
    updated_at INTEGER NOT NULL
);
CREATE TABLE services (
    provider TEXT NOT NULL,
    key TEXT NOT NULL,
    position INTEGER NOT NULL,
    name TEXT NOT NULL,
    number INTEGER NOT NULL,
    kind TEXT NOT NULL,
    scrambled INTEGER NOT NULL,
    service_id INTEGER NOT NULL,
    tune TEXT,
    pids TEXT NOT NULL,
    url TEXT,
    PRIMARY KEY (provider, key)
);
CREATE TABLE scan_progress (
    provider TEXT PRIMARY KEY,
    plan TEXT NOT NULL,
    complete INTEGER NOT NULL,
    done TEXT NOT NULL,
    queued TEXT NOT NULL
);
CREATE TABLE events (
    provider TEXT NOT NULL,
    service_id INTEGER NOT NULL,
    start INTEGER NOT NULL,
    stop INTEGER NOT NULL,
    title TEXT NOT NULL,
    text TEXT NOT NULL,
    genre TEXT NOT NULL,
    rating TEXT NOT NULL,
    PRIMARY KEY (provider, service_id, start)
);
",
    "
CREATE TABLE metadata_entries (
    service TEXT NOT NULL,
    kind TEXT NOT NULL,
    key TEXT NOT NULL,
    body TEXT NOT NULL,
    fetched_at INTEGER NOT NULL,
    ttl_secs INTEGER NOT NULL,
    PRIMARY KEY (service, kind, key)
);
CREATE TABLE queue (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    kind TEXT NOT NULL,
    key TEXT NOT NULL,
    payload TEXT NOT NULL,
    lease_until INTEGER NOT NULL DEFAULT 0,
    attempts INTEGER NOT NULL DEFAULT 0,
    created_at INTEGER NOT NULL,
    UNIQUE (kind, key)
);
CREATE TABLE posters (
    key TEXT PRIMARY KEY,
    size INTEGER NOT NULL,
    touched_at INTEGER NOT NULL
);
",
    "
CREATE TABLE guide_state (
    provider TEXT PRIMARY KEY,
    state TEXT NOT NULL,
    updated_at INTEGER NOT NULL
);
",
    "
ALTER TABLE services ADD COLUMN provider_name TEXT NOT NULL DEFAULT '';
ALTER TABLE services ADD COLUMN bouquets TEXT NOT NULL DEFAULT '[]';
ALTER TABLE services ADD COLUMN lcn INTEGER;
ALTER TABLE services ADD COLUMN hd INTEGER NOT NULL DEFAULT 0;
ALTER TABLE events ADD COLUMN crid_series TEXT NOT NULL DEFAULT '';
ALTER TABLE events ADD COLUMN crid_episode TEXT NOT NULL DEFAULT '';
ALTER TABLE events ADD COLUMN image_url TEXT NOT NULL DEFAULT '';
",
    "
CREATE TABLE work (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    source TEXT NOT NULL,
    key TEXT NOT NULL,
    kind TEXT NOT NULL,
    state TEXT NOT NULL DEFAULT 'pending',
    priority INTEGER NOT NULL DEFAULT 0,
    attempts INTEGER NOT NULL DEFAULT 0,
    next_try_at INTEGER NOT NULL DEFAULT 0,
    lease_until INTEGER NOT NULL DEFAULT 0,
    last_error TEXT NOT NULL DEFAULT '',
    detail TEXT NOT NULL DEFAULT '',
    payload TEXT NOT NULL DEFAULT '',
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    UNIQUE (source, key)
);
CREATE INDEX work_order ON work (state, priority DESC, id);
CREATE TABLE budget (
    service TEXT NOT NULL,
    day INTEGER NOT NULL,
    used INTEGER NOT NULL,
    PRIMARY KEY (service, day)
);
INSERT OR IGNORE INTO work (source, key, kind, state, priority, attempts, lease_until, payload, created_at, updated_at)
    SELECT payload, key, 'item', 'pending', 50, 0, 0, '', created_at, created_at
    FROM queue;
DROP TABLE queue;
",
];
