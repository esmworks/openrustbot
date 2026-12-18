-- What a small model noticed the person still has to see to in their own chats with a bot (`loose_ends.rs`): a
-- deadline, a reply they owe someone, a next step, or an idea they want to come back to. One with a time wakes its bot
-- before it (`reminder`, a follow-up). Closed on Today, by the bot, or by a later look at the chat.
CREATE TABLE IF NOT EXISTS loose_ends (
    id TEXT PRIMARY KEY,
    owner TEXT NOT NULL REFERENCES people(id) ON DELETE CASCADE,
    bot TEXT NOT NULL REFERENCES bots(id) ON DELETE CASCADE,
    chat TEXT,
    message TEXT,
    kind TEXT NOT NULL CHECK (kind IN ('deadline', 'reply', 'next', 'idea')),
    title TEXT NOT NULL,
    detail TEXT,
    due INTEGER,
    all_day INTEGER NOT NULL DEFAULT 0,
    reminder TEXT,
    state TEXT NOT NULL DEFAULT 'open' CHECK (state IN ('open', 'done')),
    created_at INTEGER NOT NULL,
    updated_at INTEGER NOT NULL,
    closed_at INTEGER
);
CREATE INDEX IF NOT EXISTS loose_ends_open ON loose_ends(owner, state);

-- A chat's place in the looks: what was read up to, and when it is due for a look once it went quiet.
CREATE TABLE IF NOT EXISTS loose_end_scans (
    chat TEXT PRIMARY KEY REFERENCES chats(id) ON DELETE CASCADE,
    read_until INTEGER,
    due_at INTEGER
);
CREATE INDEX IF NOT EXISTS loose_end_scans_due ON loose_end_scans(due_at);

-- Looks this server took on a day, in its own time zone, so they stay within a daily number.
CREATE TABLE IF NOT EXISTS loose_end_days (
    day TEXT PRIMARY KEY,
    scans INTEGER NOT NULL
);

-- Whether the person's chats are looked over for loose ends.
ALTER TABLE people ADD COLUMN loose_ends INTEGER NOT NULL DEFAULT 1;
