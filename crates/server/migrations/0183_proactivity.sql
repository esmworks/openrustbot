-- What a person lets their bots start by themselves (`proactivity.rs`): nothing, reminders, or reminders and the looks
-- over their work. The last is the work finder's routine being on, so only "nothing" is kept here. Nobody is moved to
-- it: someone who switched the looks at quiet chats off still gets the reminders their bots set.
ALTER TABLE people ADD COLUMN proactive_off INTEGER NOT NULL DEFAULT 0;
-- The turns bots may start by themselves in one of the person's days, and what these may cost; NULL is no such limit.
ALTER TABLE people ADD COLUMN proactive_turns INTEGER NOT NULL DEFAULT 20;
ALTER TABLE people ADD COLUMN proactive_usd REAL;
-- Paused by the person until then.
ALTER TABLE people ADD COLUMN proactive_paused_until INTEGER;

-- Whether the person asked for the follow-up, so it comes whatever they let bots start by themselves; and why one
-- waits past its time: 'due' when it was to come, 'check' when what it waits for was seen.
ALTER TABLE followups ADD COLUMN asked INTEGER NOT NULL DEFAULT 1;
ALTER TABLE followups ADD COLUMN held TEXT;
UPDATE followups SET asked = 0 WHERE id IN (
    SELECT reminder FROM loose_ends WHERE reminder IS NOT NULL
    UNION SELECT watch FROM loose_ends WHERE watch IS NOT NULL
    UNION SELECT reminder FROM promises WHERE reminder IS NOT NULL);

-- The turns bots started by themselves: for the day's limit, for what they cost, and for the person to see on Today.
CREATE TABLE proactive_turns (
    id TEXT PRIMARY KEY,
    person TEXT NOT NULL REFERENCES people(id) ON DELETE CASCADE,
    bot TEXT NOT NULL,
    chat TEXT,
    kind TEXT NOT NULL,
    what TEXT NOT NULL,
    at INTEGER NOT NULL,
    -- The words that start the turn, by which it is known as it begins; gone once it ended.
    prompt TEXT,
    turn TEXT
);
CREATE INDEX proactive_turns_person ON proactive_turns(person, at);
CREATE INDEX proactive_turns_waiting ON proactive_turns(chat) WHERE prompt IS NOT NULL;
CREATE INDEX proactive_turns_turn ON proactive_turns(turn) WHERE turn IS NOT NULL;
