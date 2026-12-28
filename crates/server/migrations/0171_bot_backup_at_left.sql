-- How much of its account's plan is left, in percent, when a bot moves to its next backup account; none to move only at
-- the limit.
ALTER TABLE bots ADD COLUMN backup_at_left INTEGER;
