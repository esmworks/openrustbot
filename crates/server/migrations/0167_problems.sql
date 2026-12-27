-- What went wrong on the server, a line for each kind (`problems.rs`): how often, when, and the last of it, with what
-- looks like a secret hidden. `told_at` is when the owner was told of it, or when it was taken as known, and
-- `waiting` is set while a notice of it has yet to go.
CREATE TABLE problems (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    source TEXT NOT NULL,
    kind TEXT NOT NULL,
    level TEXT NOT NULL,
    sample TEXT NOT NULL,
    version TEXT NOT NULL,
    count INTEGER NOT NULL,
    first_at INTEGER NOT NULL,
    last_at INTEGER NOT NULL,
    hour INTEGER NOT NULL,
    hour_count INTEGER NOT NULL,
    told_at INTEGER,
    waiting INTEGER NOT NULL DEFAULT 0,
    muted INTEGER NOT NULL DEFAULT 0,
    UNIQUE (source, kind)
);
CREATE INDEX problems_last ON problems (last_at);
