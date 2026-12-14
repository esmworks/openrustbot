-- Whether words from outside (a call to the routine's address, a mail, a watched page, an item a trigger found, an
-- event a wait step waited for) started or took the run further: such a run changes nothing without a card.
ALTER TABLE routine_runs ADD COLUMN outside INTEGER NOT NULL DEFAULT 0;
CREATE INDEX routine_runs_outside ON routine_runs (chat) WHERE outside = 1;
