-- The chat a card shows in when a bot asks it while answering another bot: the person does not read the chat in
-- which two bots talk, so the card shows where the work began, or with the manager the asking bot reports to.
ALTER TABLE cards ADD COLUMN shown_in TEXT;
