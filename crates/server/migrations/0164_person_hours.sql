-- The hours of the day a person is reminded in, and the time zone they are read in: the one their app last said, else
-- the server's. The server's own hours woke people who live elsewhere in the night.
ALTER TABLE people ADD COLUMN timezone TEXT;
ALTER TABLE people ADD COLUMN remind_from INTEGER NOT NULL DEFAULT 8;
ALTER TABLE people ADD COLUMN remind_until INTEGER NOT NULL DEFAULT 21;

-- Looks at loose ends a person's chats got on a day of theirs, so one person's chats never use up another's looks.
CREATE TABLE loose_end_looks (
    person TEXT NOT NULL REFERENCES people(id) ON DELETE CASCADE,
    day TEXT NOT NULL,
    looks INTEGER NOT NULL,
    PRIMARY KEY (person, day)
);
DROP TABLE loose_end_days;

-- Until when the person put it off: it stays open and off Today till then.
ALTER TABLE loose_ends ADD COLUMN snoozed_until INTEGER;
ALTER TABLE routine_alerts ADD COLUMN snoozed_until INTEGER;

-- The follow-up that waits for the mail this one hangs on ("I'll send it once Ada approves").
ALTER TABLE loose_ends ADD COLUMN watch TEXT;
