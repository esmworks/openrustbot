-- Each person's assistant: the one bot of theirs that is always there. It is theirs alone, heads their list, and
-- follows their work when they switch that on (`assistant`).
ALTER TABLE bots ADD COLUMN assistant INTEGER NOT NULL DEFAULT 0;
CREATE UNIQUE INDEX bots_assistant ON bots (owner) WHERE assistant = 1;
