-- A code made from a session that came through the account carries that session's ties to it: the account session
-- it was signed into and the access counter it was made under. The device paired with it then ends when the account
-- signs that session out or raises its counter, as the session it came from does.
ALTER TABLE pair_codes ADD COLUMN sid TEXT;
ALTER TABLE pair_codes ADD COLUMN epoch INTEGER;
