-- older Caskade: compatible
CREATE TABLE IF NOT EXISTS game_notes (
    account_id TEXT NOT NULL REFERENCES accounts(id) ON DELETE CASCADE,
    game_id TEXT NOT NULL REFERENCES games(id) ON DELETE CASCADE,
    body TEXT NOT NULL DEFAULT '',
    updated_at_ms INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (account_id, game_id)
);

CREATE INDEX IF NOT EXISTS game_notes_game ON game_notes (game_id);
