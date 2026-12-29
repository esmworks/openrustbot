-- A person's authenticator app, asked for where a new device gets in. One that is set up but not confirmed asks nothing.
CREATE TABLE second_factors (
    person TEXT PRIMARY KEY REFERENCES people(id) ON DELETE CASCADE,
    -- The secret the app makes its codes from, sealed and bound to the person.
    secret BLOB NOT NULL,
    confirmed_at INTEGER,
    -- The 30-second step of the last code taken: a code works once, and none before it does.
    last_step INTEGER NOT NULL DEFAULT 0,
    -- Wrong codes since `wrong_since`; past a few, none is looked at for a while.
    wrong INTEGER NOT NULL DEFAULT 0,
    wrong_since INTEGER NOT NULL DEFAULT 0
);

-- Codes that stand for one of the app's, for a phone that is lost. Each is deleted as it is used.
CREATE TABLE second_factor_recovery (
    person TEXT NOT NULL REFERENCES people(id) ON DELETE CASCADE,
    -- SHA-256 of the code, which is shown once.
    hash TEXT NOT NULL,
    PRIMARY KEY (person, hash)
);
