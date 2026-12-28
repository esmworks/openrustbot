-- Why a message's content is not here though the message came: `view_once` (WhatsApp gives it to the phone alone) or
-- `unreadable` (it could not be decrypted, and may still come). Such a row is also `withheld`, so nothing takes its
-- empty words for what was said.
ALTER TABLE whatsapp_messages ADD COLUMN missing TEXT;
