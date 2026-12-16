-- A person's turn that failed as the AI provider was out of reach or overloaded, before it did anything, and when it
-- is tried again (`outage_retry`): one a chat, for its newest message of the person's.
CREATE TABLE outage_retries (
    chat TEXT PRIMARY KEY REFERENCES chats(id) ON DELETE CASCADE,
    message TEXT NOT NULL,
    sent TEXT NOT NULL,
    attempt INTEGER NOT NULL,
    first_at INTEGER NOT NULL,
    next_at INTEGER NOT NULL
);
