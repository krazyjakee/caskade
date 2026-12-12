-- older Caskade: compatible
CREATE TABLE IF NOT EXISTS game_controls (
    game_id TEXT PRIMARY KEY REFERENCES games(id) ON DELETE CASCADE,
    record_json TEXT NOT NULL,
    updated_at_ms INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE IF NOT EXISTS game_cheats (
    game_id TEXT PRIMARY KEY REFERENCES games(id) ON DELETE CASCADE,
    record_json TEXT NOT NULL,
    updated_at_ms INTEGER NOT NULL DEFAULT 0
);

CREATE TABLE IF NOT EXISTS controller_remaps (
    scope_key TEXT PRIMARY KEY,
    platform_id TEXT NOT NULL,
    game_id TEXT REFERENCES games(id) ON DELETE CASCADE,
    record_json TEXT NOT NULL,
    updated_at_ms INTEGER NOT NULL DEFAULT 0
);

CREATE INDEX IF NOT EXISTS controller_remaps_platform ON controller_remaps (platform_id);
CREATE INDEX IF NOT EXISTS controller_remaps_game ON controller_remaps (game_id);

CREATE TABLE IF NOT EXISTS dat_verifications (
    platform_id TEXT PRIMARY KEY,
    dat_path TEXT NOT NULL,
    dat_name TEXT NOT NULL,
    record_json TEXT NOT NULL,
    updated_at_ms INTEGER NOT NULL DEFAULT 0
);
