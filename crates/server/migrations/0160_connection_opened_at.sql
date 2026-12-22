-- When the person last opened a connection to their bots: signed in, or changed who sees it and what it may do. What
-- waited in the service before then is new to them, though its own times are older. `updated_at` also moves when a
-- token is renewed, which opens nothing.
ALTER TABLE connections ADD COLUMN opened_at INTEGER;
