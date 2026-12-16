-- A bot asked the person to connect a service it lacks (`request_connection`): when the person connects it and the
-- bot may use it, the chat is woken to go on with the work. Kept here, not in memory, as the server restarts on
-- every update while the person may take days to connect.
CREATE TABLE connection_requests (
    id TEXT PRIMARY KEY,
    -- The person asked, whose connection it waits for: on a bot shared with others, only theirs wakes the chat.
    owner TEXT NOT NULL REFERENCES people(id) ON DELETE CASCADE,
    bot TEXT NOT NULL REFERENCES bots(id) ON DELETE CASCADE,
    chat TEXT NOT NULL REFERENCES chats(id) ON DELETE CASCADE,
    -- The catalog entry (`connections.json`) it waits for.
    service TEXT NOT NULL,
    -- What the bot will do once it is connected, given back to it then.
    note TEXT NOT NULL,
    -- The card that asked.
    card TEXT NOT NULL,
    -- Asked in a turn a script started with an ask key: the turn woken later carries that mark.
    asked INTEGER NOT NULL DEFAULT 0,
    -- open | done | dropped
    status TEXT NOT NULL DEFAULT 'open',
    closed_at INTEGER,
    created_at INTEGER NOT NULL
);
CREATE UNIQUE INDEX connection_requests_open ON connection_requests(chat, service) WHERE status = 'open';
CREATE INDEX connection_requests_by_owner ON connection_requests(owner, status);
