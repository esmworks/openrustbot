-- The WhatsApp numbers a routine's run may write to without a card (`whatsapp/recipients.rs`). Only the person sets
-- them, from the routine's page; no bot tool reads or changes this table. A routine with no rows sends as before:
-- on a card while the person reads its chat, or else as a draft. A number is kept as its digits with the country
-- code, the way chats are kept, so the same number written two ways is one row.
CREATE TABLE routine_whatsapp_recipients (
    routine TEXT NOT NULL REFERENCES routines(id) ON DELETE CASCADE,
    link TEXT NOT NULL REFERENCES whatsapp_links(id) ON DELETE CASCADE,
    number TEXT NOT NULL,
    added_at INTEGER NOT NULL,
    PRIMARY KEY (routine, number)
);
