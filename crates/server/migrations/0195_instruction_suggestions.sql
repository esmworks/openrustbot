-- What a person said against a bot's work, waiting to be gone over for a change to its instructions
-- (`instruction_review.rs`): a message that corrected it, or an approval card they refused. A row is keyed by that
-- message or card and stays a while after it was read, so the same one is never gone over twice.
CREATE TABLE instruction_signals (
    id TEXT PRIMARY KEY,
    person TEXT NOT NULL REFERENCES people(id) ON DELETE CASCADE,
    bot TEXT NOT NULL REFERENCES bots(id) ON DELETE CASCADE,
    chat TEXT NOT NULL REFERENCES chats(id) ON DELETE CASCADE,
    kind TEXT NOT NULL,
    -- The person's words, and for a card the step they refused.
    said TEXT NOT NULL DEFAULT '',
    step TEXT NOT NULL DEFAULT '',
    at INTEGER NOT NULL,
    tries INTEGER NOT NULL DEFAULT 0,
    done INTEGER NOT NULL DEFAULT 0
);
CREATE INDEX instruction_signals_open ON instruction_signals (done, at);

-- Changes to a bot's instructions proposed from those, each open until its person accepts or dismisses it.
CREATE TABLE instruction_suggestions (
    id TEXT PRIMARY KEY,
    person TEXT NOT NULL REFERENCES people(id) ON DELETE CASCADE,
    bot TEXT NOT NULL REFERENCES bots(id) ON DELETE CASCADE,
    chat TEXT REFERENCES chats(id) ON DELETE SET NULL,
    signal TEXT NOT NULL UNIQUE,
    kind TEXT NOT NULL,
    title TEXT NOT NULL DEFAULT '',
    reason TEXT NOT NULL,
    quote TEXT NOT NULL,
    old TEXT NOT NULL,
    new TEXT NOT NULL,
    base TEXT NOT NULL,
    base_version TEXT,
    created_at INTEGER NOT NULL
);
CREATE INDEX instruction_suggestions_person ON instruction_suggestions (person, bot);

-- Changes the person did not want, so they are not proposed again.
CREATE TABLE instruction_refusals (
    person TEXT NOT NULL REFERENCES people(id) ON DELETE CASCADE,
    bot TEXT NOT NULL REFERENCES bots(id) ON DELETE CASCADE,
    old TEXT NOT NULL,
    new TEXT NOT NULL,
    at INTEGER NOT NULL,
    PRIMARY KEY (person, bot, old, new)
);
