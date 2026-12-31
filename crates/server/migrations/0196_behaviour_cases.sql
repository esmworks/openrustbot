-- Small scenarios a bot's instructions, a skill or a routine has to pass (`behaviour_cases.rs`).
CREATE TABLE bot_cases (
    id TEXT PRIMARY KEY,
    bot TEXT NOT NULL REFERENCES bots(id) ON DELETE CASCADE,
    -- Who wrote it, or whom the bot proposed it to while `waiting`.
    person TEXT NOT NULL REFERENCES people(id) ON DELETE CASCADE,
    name TEXT NOT NULL,
    why TEXT NOT NULL DEFAULT '',
    kind TEXT NOT NULL,
    of TEXT NOT NULL DEFAULT '',
    say TEXT NOT NULL,
    expect TEXT NOT NULL,
    waiting INTEGER NOT NULL DEFAULT 0,
    -- When it was last written: a run from before says nothing of the case as it is.
    changed_at INTEGER NOT NULL
);
CREATE INDEX bot_cases_bot ON bot_cases (bot, kind, of);
-- A routine's cases check nothing once it is gone.
CREATE TRIGGER bot_cases_routine_gone AFTER DELETE ON routines BEGIN
    DELETE FROM bot_cases WHERE kind = 'routine' AND of = OLD.id;
END;

-- The chat a person's cases of a bot run in. Whatever runs in it is held to looking, also after a restart.
CREATE TABLE bot_case_chats (
    chat TEXT PRIMARY KEY REFERENCES chats(id) ON DELETE CASCADE,
    bot TEXT NOT NULL REFERENCES bots(id) ON DELETE CASCADE,
    person TEXT NOT NULL REFERENCES people(id) ON DELETE CASCADE
);
CREATE INDEX bot_case_chats_bot ON bot_case_chats (bot, person);

-- What they found, told to the person who ran them, as an answer may hold what is in that person's notes.
CREATE TABLE bot_case_runs (
    id TEXT PRIMARY KEY,
    bot TEXT NOT NULL REFERENCES bots(id) ON DELETE CASCADE,
    person TEXT NOT NULL REFERENCES people(id) ON DELETE CASCADE,
    origin TEXT NOT NULL,
    kind TEXT,
    of TEXT NOT NULL DEFAULT '',
    -- The text it tried in place of the saved one, by its fingerprint.
    tried TEXT,
    status TEXT NOT NULL,
    count INTEGER NOT NULL,
    results TEXT NOT NULL DEFAULT '[]',
    model TEXT,
    started_at INTEGER NOT NULL,
    ended_at INTEGER,
    -- Why cases were left out: `server` (it stopped), `time`, or a spending limit in words.
    error TEXT
);
CREATE INDEX bot_case_runs_person ON bot_case_runs (bot, person, started_at);
CREATE UNIQUE INDEX bot_case_runs_one ON bot_case_runs (bot) WHERE status = 'running';
