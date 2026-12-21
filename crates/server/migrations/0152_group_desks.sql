-- A bot of a group chat whose only person is its owner works at a desk: a chat of its own with that person, kept out of
-- sight as a thread's is, where it has its tools and does not hold up the other bots; what it says is posted in the
-- group chat.
ALTER TABLE group_chat_bots ADD COLUMN desk TEXT REFERENCES chats(id) ON DELETE SET NULL;
-- The change-log number of the last message of the group chat the desk's session was told of.
ALTER TABLE group_chat_bots ADD COLUMN desk_upto INTEGER NOT NULL DEFAULT 0;
-- Set while a turn runs at the desk, so a start knows whose answer the restart cut off.
ALTER TABLE group_chat_bots ADD COLUMN desk_working INTEGER NOT NULL DEFAULT 0;
