-- How each person writes to others, learned from what they sent themselves (`writing_voice.rs`). What was learned is
-- a note about the person (`notes`), so they read, change and forget it where they do every other; this keeps which
-- note it is and the words the server gave it last. A note that says something else by now was changed by the person
-- or a bot they told to, and is left as it is; one that is gone is not written again.
CREATE TABLE writing_voice (
    person TEXT PRIMARY KEY REFERENCES people(id) ON DELETE CASCADE,
    note TEXT,
    text TEXT,
    -- When the person's sent messages were last gone over, in Unix milliseconds.
    looked_at INTEGER NOT NULL
);

-- What a bot wrote in the person's name and what the person made of it on the card before it went.
CREATE TABLE writing_voice_edits (
    id TEXT PRIMARY KEY,
    person TEXT NOT NULL REFERENCES people(id) ON DELETE CASCADE,
    before TEXT NOT NULL,
    after TEXT NOT NULL,
    at INTEGER NOT NULL
);
CREATE INDEX writing_voice_edits_person ON writing_voice_edits (person, at);

-- Digests of the mails bots wrote from the person's account. Gmail keeps them among the person's own sent mail with
-- nothing to tell them apart, and a bot must not learn the person's manner from its own words.
CREATE TABLE writing_voice_prints (
    person TEXT NOT NULL REFERENCES people(id) ON DELETE CASCADE,
    print TEXT NOT NULL,
    at INTEGER NOT NULL,
    PRIMARY KEY (person, print)
);
