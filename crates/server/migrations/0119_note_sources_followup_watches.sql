-- The message a bot learned a note from, so the person can see what was said. The chat is cleared with the chat;
-- the message id and its time are read only while the chat is there.
ALTER TABLE notes ADD COLUMN source_chat TEXT REFERENCES chats(id) ON DELETE SET NULL;
ALTER TABLE notes ADD COLUMN source_message TEXT;
ALTER TABLE notes ADD COLUMN source_at INTEGER;

-- A follow-up that waits for something instead of only a time: a page that changes or holds some words, or a file
-- in the bot's folder. `watch` is the JSON of `protocol::FollowUpWatch` without what the looks found; `due_at` is
-- then when it gives up. The page's last text is kept to tell what changed.
ALTER TABLE followups ADD COLUMN watch TEXT;
ALTER TABLE followups ADD COLUMN next_check_at INTEGER;
ALTER TABLE followups ADD COLUMN checked_at INTEGER;
ALTER TABLE followups ADD COLUMN trouble TEXT;
ALTER TABLE followups ADD COLUMN watch_hash TEXT;
ALTER TABLE followups ADD COLUMN watch_text TEXT;
CREATE INDEX followups_check ON followups(next_check_at) WHERE status = 'open' AND watch IS NOT NULL;
