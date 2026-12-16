-- The newest saved message a person's turn took (`Hub::unanswered_since`): words saved while it opened that it did not
-- take still wait after a restart, though they are older than the turn. None for a turn that took no saved message,
-- whose start then tells which words it took.
ALTER TABLE turns ADD COLUMN took_through TEXT;
