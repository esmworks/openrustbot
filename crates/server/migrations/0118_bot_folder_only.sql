-- Whether a bot's agent stays in its folders in its owner's own chats too. Full access reaches the whole computer
-- there unless the owner keeps the bot to its folders.
ALTER TABLE bots ADD COLUMN folder_only INTEGER NOT NULL DEFAULT 0;
