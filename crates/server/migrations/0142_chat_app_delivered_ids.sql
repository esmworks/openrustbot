-- The bot messages of a chat app place sent in the millisecond of its mark, by id, space-separated: two answers can be
-- made in one millisecond, and the one saved after the first went must still go (`chatapp_out.rs`). A mark from
-- before this counts every bot message of its millisecond as sent, as it did.
ALTER TABLE chat_app_links ADD COLUMN delivered_ids TEXT NOT NULL DEFAULT '';
ALTER TABLE chat_app_channels ADD COLUMN delivered_ids TEXT NOT NULL DEFAULT '';
UPDATE chat_app_links SET delivered_ids = COALESCE((SELECT group_concat(m.id, ' ') FROM messages m
    WHERE m.chat = chat_app_links.chat AND m.author_kind = 'bot' AND m.created_at = chat_app_links.delivered_at), '');
UPDATE chat_app_channels SET delivered_ids = COALESCE((SELECT group_concat(m.id, ' ') FROM messages m
    WHERE m.chat = chat_app_channels.chat AND m.author_kind = 'bot' AND m.created_at = chat_app_channels.delivered_at), '');
