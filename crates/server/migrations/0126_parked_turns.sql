-- Work nobody asked for just now that waits while its bot's AI plan is nearly used up, kept over a restart
-- (`plan_gate`): a wake (`thread` null) or a thread's turn, and when it may go on.
CREATE TABLE parked_turns (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    chat TEXT NOT NULL REFERENCES chats(id) ON DELETE CASCADE,
    prompt TEXT NOT NULL,
    thread TEXT,
    asked INTEGER NOT NULL DEFAULT 0,
    parked_at INTEGER NOT NULL,
    until INTEGER NOT NULL
);
CREATE INDEX parked_turns_by_chat ON parked_turns(chat);
