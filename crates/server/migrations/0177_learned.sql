-- What happened to a bot's skills, so a person can see what they said before and take a change back
-- (`skill_history.rs`), as `note_history` does for notes. Kept 90 days. `by` is person (then `person` says who), bot,
-- shared (a skill given to every bot) or outside (the file was found changed).
CREATE TABLE skill_history (
    id TEXT PRIMARY KEY,
    bot TEXT NOT NULL REFERENCES bots(id) ON DELETE CASCADE,
    name TEXT NOT NULL,
    before TEXT,
    after TEXT,
    by TEXT NOT NULL,
    person TEXT REFERENCES people(id) ON DELETE SET NULL,
    at INTEGER NOT NULL
);
CREATE INDEX skill_history_bot ON skill_history(bot, name, at);

-- When a bot's chats were last looked over for repeated work that could become a skill (`skill_finder.rs`).
CREATE TABLE skill_looks (
    person TEXT NOT NULL REFERENCES people(id) ON DELETE CASCADE,
    bot TEXT NOT NULL REFERENCES bots(id) ON DELETE CASCADE,
    looked_at INTEGER NOT NULL,
    PRIMARY KEY (person, bot)
);

-- Proposed skills the person did not want, so a look does not propose them again.
CREATE TABLE skill_refusals (
    person TEXT NOT NULL REFERENCES people(id) ON DELETE CASCADE,
    bot TEXT NOT NULL REFERENCES bots(id) ON DELETE CASCADE,
    name TEXT NOT NULL,
    description TEXT NOT NULL,
    at INTEGER NOT NULL,
    PRIMARY KEY (person, bot, name)
);
