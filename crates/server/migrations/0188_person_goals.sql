-- The goal a person set for a chat, which its bot goes on toward by itself until the command ends well. Kept, unlike the
-- goal a bot sets for its own work, as it runs over many turns and a restart in the middle must not end it unsaid.
CREATE TABLE person_goals (
    chat TEXT PRIMARY KEY REFERENCES chats(id) ON DELETE CASCADE,
    goal TEXT NOT NULL,
    set_at INTEGER NOT NULL
);
