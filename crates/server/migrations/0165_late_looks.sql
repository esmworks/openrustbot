-- How many of the day's looks went to chats left over from an earlier day: they have a share of their own, so what is
-- left over never takes the looks of what the person says today.
ALTER TABLE loose_end_looks ADD COLUMN late INTEGER NOT NULL DEFAULT 0;
