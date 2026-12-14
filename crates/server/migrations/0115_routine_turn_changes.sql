-- What a bot made, changed or deleted of routines in a chat, with the routine as it was, so rewinding the chat takes
-- it back.
CREATE TABLE routine_turn_changes (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    chat TEXT NOT NULL,
    at INTEGER NOT NULL,
    owner TEXT NOT NULL,
    routine TEXT NOT NULL,
    kind TEXT NOT NULL,
    before TEXT
);
CREATE INDEX routine_turn_changes_chat ON routine_turn_changes (chat, at);
