-- A routine's open alerts (`routine_alerts`): one row a matter, under the key its runs keep for it; a row its latest
-- list left out is resolved and deleted. `told` is set once the person was told of it as due soon.
CREATE TABLE routine_alerts (
    routine TEXT NOT NULL REFERENCES routines(id) ON DELETE CASCADE,
    key TEXT NOT NULL,
    title TEXT NOT NULL,
    detail TEXT,
    due INTEGER,
    first_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    told INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (routine, key)
);
