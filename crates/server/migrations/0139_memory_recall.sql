-- The notes the chat's session was handed unasked (`memory_recall.rs`), as `session` then the note ids, one a line:
-- a note handed once stays in the session's own conversation, so it is not handed again until the session is new or
-- was summed up.
ALTER TABLE chats ADD COLUMN recalled TEXT;
