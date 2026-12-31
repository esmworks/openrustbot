-- What a group chat is about, in its owner's words: every bot of the chat reads it with each message, so the people
-- need not say it again and it need not stand in each bot's own instructions.
ALTER TABLE chats ADD COLUMN brief TEXT;
