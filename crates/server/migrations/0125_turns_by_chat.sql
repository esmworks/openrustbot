-- Whether a chat's recent turns read something from outside is asked before a note is changed (`outside_read`);
-- without this every such ask scans all turns.
CREATE INDEX turns_by_chat ON turns(chat, started_at);
