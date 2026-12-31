-- What a bot does and may do, whole, as each change left it: its instructions, gates and handover are written from
-- several places, and once replaced the words before were gone.
CREATE TABLE bot_versions (
    -- Which came first; a time could be shared by two.
    n INTEGER PRIMARY KEY,
    id TEXT NOT NULL UNIQUE,
    bot TEXT NOT NULL REFERENCES bots(id) ON DELETE CASCADE,
    at INTEGER NOT NULL,
    by TEXT NOT NULL,
    person TEXT,
    source TEXT,
    -- The names of what differs from the version before, as a JSON list.
    fields TEXT NOT NULL,
    content TEXT NOT NULL
);
CREATE INDEX bot_versions_bot ON bot_versions (bot);
