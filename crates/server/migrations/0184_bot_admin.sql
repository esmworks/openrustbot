-- What of the server's own running a bot may see and do for the manager who has it (`bot_admin.rs`): the rights as one
-- JSON list. A bot without a line has none, and turning the feature off deletes them all.
CREATE TABLE bot_admin (
    bot TEXT PRIMARY KEY REFERENCES bots(id) ON DELETE CASCADE,
    rights TEXT NOT NULL,
    granted_by TEXT NOT NULL,
    granted_at INTEGER NOT NULL,
    -- NULL stands until it is taken back.
    expires_at INTEGER,
    used_at INTEGER
);
