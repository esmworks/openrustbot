-- Whom a message that names no bot is offered to in a group chat, as its owner chose (`protocol::GroupRoute`, as JSON);
-- none for a chat where it goes to every bot.
ALTER TABLE chats ADD COLUMN group_routing TEXT;
