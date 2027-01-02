CREATE TABLE games(
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    title TEXT NOT NULL,
    folder_path TEXT NOT NULL,
    folder_key TEXT NOT NULL UNIQUE,
    exe_path TEXT, working_dir TEXT, launch_args TEXT,
    run_as_admin INTEGER NOT NULL DEFAULT 0,
    engine TEXT, fingerprint TEXT, exe_size INTEGER NOT NULL DEFAULT 0,
    vndb_id TEXT, identify_state INTEGER NOT NULL DEFAULT 0, meta_updated_utc TEXT,
    status INTEGER NOT NULL DEFAULT 0, favorite INTEGER NOT NULL DEFAULT 0, hidden INTEGER NOT NULL DEFAULT 0,
    user_rating INTEGER, user_review TEXT, notes TEXT,
    date_added_utc TEXT NOT NULL, last_played_utc TEXT,
    total_seconds INTEGER NOT NULL DEFAULT 0, last_session_seconds INTEGER NOT NULL DEFAULT 0,
    is_missing INTEGER NOT NULL DEFAULT 0,
    cover_path TEXT, banner_path TEXT,
    custom_cover INTEGER NOT NULL DEFAULT 0, custom_banner INTEGER NOT NULL DEFAULT 0,
    upscale_profile_id INTEGER, custom_genres TEXT,
    wrapper_path TEXT, wrapper_args TEXT, extra_process_names TEXT);

CREATE INDEX ix_games_vndb ON games(vndb_id);

CREATE INDEX ix_games_fingerprint ON games(fingerprint);

CREATE TABLE vn_meta(vndb_id TEXT PRIMARY KEY, json TEXT NOT NULL, fetched_utc TEXT NOT NULL);

CREATE TABLE sessions(
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    game_id INTEGER NOT NULL REFERENCES games(id) ON DELETE CASCADE,
    start_utc TEXT NOT NULL, end_utc TEXT,
    duration_seconds INTEGER NOT NULL DEFAULT 0,
    last_heartbeat_utc TEXT NOT NULL,
    state INTEGER NOT NULL DEFAULT 0,
    exe_path TEXT);

CREATE INDEX ix_sessions_game ON sessions(game_id);

CREATE TABLE screenshots(
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    game_id INTEGER NOT NULL REFERENCES games(id) ON DELETE CASCADE,
    file_path TEXT NOT NULL,
    created_utc TEXT NOT NULL, added_utc TEXT NOT NULL,
    width INTEGER NOT NULL DEFAULT 0, height INTEGER NOT NULL DEFAULT 0,
    file_size INTEGER NOT NULL DEFAULT 0,
    source TEXT, note TEXT);

CREATE INDEX ix_screenshots_game ON screenshots(game_id);

CREATE TABLE collections(id INTEGER PRIMARY KEY AUTOINCREMENT, name TEXT NOT NULL, sort_order INTEGER NOT NULL DEFAULT 0, created_utc TEXT);

CREATE TABLE collection_games(
    collection_id INTEGER NOT NULL REFERENCES collections(id) ON DELETE CASCADE,
    game_id INTEGER NOT NULL REFERENCES games(id) ON DELETE CASCADE,
    PRIMARY KEY(collection_id, game_id));

CREATE TABLE upscale_profiles(
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    name TEXT NOT NULL,
    game_id INTEGER REFERENCES games(id) ON DELETE CASCADE,
    is_builtin INTEGER NOT NULL DEFAULT 0,
    json TEXT NOT NULL);

CREATE TABLE app_meta(key TEXT PRIMARY KEY, value TEXT);
