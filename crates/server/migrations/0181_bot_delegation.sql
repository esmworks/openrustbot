-- Whom a bot may give work to, what it is labelled, and who gets its work when it cannot go on (`delegation.rs`), as
-- one JSON text. A bot with no line here writes to any of its person's bots.
CREATE TABLE bot_delegation (
    bot TEXT PRIMARY KEY REFERENCES bots(id) ON DELETE CASCADE,
    rule TEXT NOT NULL,
    updated_at INTEGER NOT NULL
);

-- The chats whose work was handed on because their bot could not go on, until a turn there ends well: a routine that
-- fails every hour is handed on once, and a message of the person's that is tried again (`asked`) is not again.
CREATE TABLE bot_escalations (
    chat TEXT PRIMARY KEY REFERENCES chats(id) ON DELETE CASCADE,
    asked TEXT,
    at INTEGER NOT NULL
);
