-- Work that began in a chat others read too: what is kept to go on later keeps that, as those others may have asked for
-- it and read what comes of it (`turn_info::Marks`).
ALTER TABLE parked_turns ADD COLUMN shared INTEGER NOT NULL DEFAULT 0;
ALTER TABLE turns_to_resume ADD COLUMN shared INTEGER NOT NULL DEFAULT 0;
ALTER TABLE connection_requests ADD COLUMN shared INTEGER NOT NULL DEFAULT 0;
-- The server asked the card itself, before it acts for the chat's owner: in a chat others read too, only the owner
-- answers it, which the apps show.
ALTER TABLE cards ADD COLUMN by_server INTEGER NOT NULL DEFAULT 0;
