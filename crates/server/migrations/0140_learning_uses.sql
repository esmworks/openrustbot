-- What a bot worked with in each chat, so the review of that chat (`memory_review.rs`) can mend the note or skill the
-- person corrected there, and not one another chat used.
-- The chat a skill was loaded in. Loads from before this have none.
ALTER TABLE skill_loads ADD COLUMN chat TEXT;
CREATE INDEX skill_loads_chat ON skill_loads (chat, at);
-- Each time a note was handed to a bot with a turn or found by its search, in a chat; kept 30 days (`notes::mark_used`).
CREATE TABLE note_uses (
    note TEXT NOT NULL REFERENCES notes(id) ON DELETE CASCADE,
    chat TEXT NOT NULL REFERENCES chats(id) ON DELETE CASCADE,
    at INTEGER NOT NULL
);
CREATE INDEX note_uses_chat ON note_uses (chat, at);
CREATE INDEX note_uses_at ON note_uses (at);
