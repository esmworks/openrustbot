-- When the server kept each message of a chat, by its own clock and later than every message of the chat kept before
-- it, and the chat's newest such time. A routine that watches a chat takes what came after the last message it was
-- given by this time: the time a message was written is the sender's, only to the second, and a message may arrive
-- after a newer one, so by that time two messages of one second, or one that came late, would be left out.
ALTER TABLE whatsapp_messages ADD COLUMN kept_at INTEGER;
ALTER TABLE whatsapp_chats ADD COLUMN kept_at INTEGER;
UPDATE whatsapp_messages SET kept_at = at;
UPDATE whatsapp_chats SET kept_at = (SELECT MAX(m.kept_at) FROM whatsapp_messages m WHERE m.link = whatsapp_chats.link AND m.chat = whatsapp_chats.chat);
CREATE INDEX whatsapp_messages_kept_at ON whatsapp_messages (link, chat, kept_at);
