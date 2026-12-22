-- Whether the people a bot is shared with read and write in this chat too. Null while its owner has not said: a bot
-- shared before there was a choice was shared with the word that its chats stay their owner's, so they are asked first.
ALTER TABLE chats ADD COLUMN together INTEGER;
