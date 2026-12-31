-- What an ask key opens beyond asking the bots (`ask_mcp`), as its scopes joined by commas; none for a key that only asks.
ALTER TABLE ask_keys ADD COLUMN scopes TEXT;

-- The tasks and routine runs a key made, which it may look at without reading everything, and the tasks it wrote on
-- (`comment`). Kept when the key is deleted: a task goes on being worked on as a program's words (`asked_words`).
CREATE TABLE ask_key_made (
    key TEXT NOT NULL,
    kind TEXT NOT NULL,
    target TEXT NOT NULL,
    at INTEGER NOT NULL,
    PRIMARY KEY (kind, target, key)
) WITHOUT ROWID;

-- What was called with a person's keys: names and ids only, never the words sent or given back. Kept apart from
-- `access_log`, which a client that looks every few seconds would fill.
CREATE TABLE ask_key_calls (
    id INTEGER PRIMARY KEY,
    person TEXT NOT NULL REFERENCES people(id) ON DELETE CASCADE,
    key TEXT NOT NULL,
    key_name TEXT NOT NULL,
    tool TEXT NOT NULL,
    target TEXT,
    outcome TEXT NOT NULL,
    at INTEGER NOT NULL
);
CREATE INDEX ask_key_calls_key ON ask_key_calls(person, key, id);
