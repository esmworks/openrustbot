-- The apps' crashes are kept beside the server's own problems: `app` says whose each is ('server', 'desktop' or
-- 'phone'). A part of the code may be in both the server and an app, so the app is part of what makes a kind one, and
-- the table is made anew, as SQLite cannot change what is unique in one that exists.
CREATE TABLE problems_new (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    app TEXT NOT NULL DEFAULT 'server',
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
    UNIQUE (app, source, kind)
);
INSERT INTO problems_new (id, source, kind, level, sample, version, count, first_at, last_at, hour, hour_count, told_at, waiting, muted)
    SELECT id, source, kind, level, sample, version, count, first_at, last_at, hour, hour_count, told_at, waiting, muted FROM problems;
DROP TABLE problems;
ALTER TABLE problems_new RENAME TO problems;
CREATE INDEX problems_last ON problems (last_at);
