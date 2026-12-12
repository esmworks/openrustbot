-- The server can be linked to the openrustbot.com account as well as to its own account service. That account knows a
-- server by an id the server chooses and an Ed25519 key it holds, and tells it of access changes only by raising a
-- counter, so the link keeps its kind and key, and a session the counter it came in on.
ALTER TABLE account_link ADD COLUMN kind TEXT NOT NULL DEFAULT 'own';
-- The Ed25519 secret key the server registered, sealed with the server's secret key; openrustbot.com links only.
ALTER TABLE account_link ADD COLUMN host_key BLOB;
-- The access counter of the ticket a session was made from; a session from an older counter is ended.
ALTER TABLE device_sessions ADD COLUMN epoch INTEGER;
-- The id the server gave itself on openrustbot.com. It outlives an unlink, so a server linked again by the same owner
-- comes back as the same server, with its members.
CREATE TABLE host_identity (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    host_id TEXT NOT NULL
);
