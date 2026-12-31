-- Whether and how often a bot's finished tasks and routine runs are gone over for what they taught (`run_lessons.rs`),
-- for its owner alone. No row means never. Work that ended up to `read_until` was gone over already.
CREATE TABLE bot_run_lessons (
    bot TEXT PRIMARY KEY REFERENCES bots(id) ON DELETE CASCADE,
    person TEXT NOT NULL REFERENCES people(id) ON DELETE CASCADE,
    every TEXT NOT NULL,
    read_until INTEGER NOT NULL DEFAULT 0,
    looked_at INTEGER,
    error TEXT
);

-- Notes suggested from that work, each open until the person accepts or dismisses it. `work` is where it came from, as
-- JSON; `note` is the note whose words it would replace, which said `before`.
CREATE TABLE note_suggestions (
    id TEXT PRIMARY KEY,
    person TEXT NOT NULL REFERENCES people(id) ON DELETE CASCADE,
    bot TEXT NOT NULL REFERENCES bots(id) ON DELETE CASCADE,
    text TEXT NOT NULL,
    note TEXT,
    before TEXT,
    reason TEXT NOT NULL,
    quote TEXT NOT NULL,
    work TEXT NOT NULL,
    created_at INTEGER NOT NULL
);
CREATE INDEX note_suggestions_person ON note_suggestions (person, bot);

-- What the person did not want of it, so it is not suggested again: a note's words, or a skill's name and new text.
CREATE TABLE lesson_refusals (
    person TEXT NOT NULL REFERENCES people(id) ON DELETE CASCADE,
    bot TEXT NOT NULL REFERENCES bots(id) ON DELETE CASCADE,
    kind TEXT NOT NULL,
    about TEXT NOT NULL,
    text TEXT NOT NULL,
    at INTEGER NOT NULL,
    PRIMARY KEY (person, bot, kind, about, text)
);

-- Skills and changes of instructions are suggested from that work beside the ones from chats.
ALTER TABLE skill_suggestions ADD COLUMN reason TEXT NOT NULL DEFAULT '';
ALTER TABLE skill_suggestions ADD COLUMN work TEXT;
ALTER TABLE instruction_suggestions ADD COLUMN work TEXT;
