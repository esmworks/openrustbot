-- What bots did, as `search_chats` finds it: the words of each message's steps, apart from the messages' own words so
-- the person's search keeps finding only what was said. The messages there are indexed as the database opens.
CREATE VIRTUAL TABLE steps_fts USING fts5(folded, message UNINDEXED, tokenize = 'unicode61 remove_diacritics 2');
INSERT OR IGNORE INTO search_refold SELECT 'steps', id FROM messages WHERE author_kind = 'bot' AND parts LIKE '%"kind":"tool"%';
