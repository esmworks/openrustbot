-- Someone invited to one bot rather than to the server (`guests.rs`). Kept apart from the role, which the account
-- service gives with every ticket and knows nothing of guests: to it they are a member.
ALTER TABLE people ADD COLUMN guest INTEGER NOT NULL DEFAULT 0;
