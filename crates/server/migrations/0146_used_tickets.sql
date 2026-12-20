-- The tickets the server has taken, by their id, until they expire: a ticket is used once, and the verifier's own
-- memory of them ends with the process, so one shown again within its minute after a restart would pass.
CREATE TABLE used_tickets (jti TEXT PRIMARY KEY, expires_at INTEGER NOT NULL);
