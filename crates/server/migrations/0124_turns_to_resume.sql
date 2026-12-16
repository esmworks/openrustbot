-- A person's turn the server cut, as it stopped for a restart, right after a step ended and before the next began: no
-- step was half run, so the next start goes on with it by itself, once. `asked` keeps the ask-key mark of the words
-- that started it, which the server otherwise holds only in memory.
CREATE TABLE turns_to_resume (
    chat TEXT PRIMARY KEY REFERENCES chats(id) ON DELETE CASCADE,
    turn TEXT NOT NULL,
    asked INTEGER NOT NULL DEFAULT 0,
    cut_at INTEGER NOT NULL
);
