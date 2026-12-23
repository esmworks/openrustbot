-- Whether a message names the linked person with an @: in a group that is what sets words said to them apart from the
-- rest of the talk. What was kept before it was looked at names nobody.
ALTER TABLE whatsapp_messages ADD COLUMN mentions_me INTEGER NOT NULL DEFAULT 0;
