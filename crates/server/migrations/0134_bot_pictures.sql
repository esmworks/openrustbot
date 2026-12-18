-- The pictures bots are given as their face, kept once by the hash a bot's avatar names them by (`picture:<hash>`), so
-- a bot's list and its events carry the short name and each app fetches the picture once. A picture no bot names any
-- more is removed the next time a bot's face changes.
CREATE TABLE IF NOT EXISTS bot_pictures (
    hash TEXT PRIMARY KEY,
    data BLOB NOT NULL,
    created_at INTEGER NOT NULL
);
