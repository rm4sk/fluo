ALTER TABLE games ADD COLUMN vndb_notes TEXT;

CREATE TABLE vndb_sync_state(
    game_id INTEGER NOT NULL REFERENCES games(id) ON DELETE CASCADE,
    field TEXT NOT NULL,
    vndb_id TEXT NOT NULL,
    local_value TEXT,
    server_value TEXT,
    server_known INTEGER NOT NULL DEFAULT 0,
    local_modified_utc TEXT,
    synced_utc TEXT,
    pending INTEGER NOT NULL DEFAULT 0,
    conflict_value TEXT,
    conflict_kind TEXT,
    last_error TEXT,
    attempts INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY(game_id, field));

CREATE TABLE vndb_sync_log(
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    time_utc TEXT NOT NULL,
    game_id INTEGER, vndb_id TEXT,
    operation TEXT NOT NULL, fields TEXT, result TEXT NOT NULL, message TEXT);

CREATE INDEX ix_vndb_sync_log_time ON vndb_sync_log(time_utc);

CREATE TABLE translations(key TEXT PRIMARY KEY, service TEXT NOT NULL, lang TEXT NOT NULL, text TEXT NOT NULL, created_utc TEXT NOT NULL);
