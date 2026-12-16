-- What routine runs that went on in sessions of their own reported, for the chat's own session, which saw none of
-- them (`routine_session`): a JSON array of short texts, oldest first, told with its next turn and then cleared.
ALTER TABLE chats ADD COLUMN run_digests TEXT;
-- The agent session a run in the main chat goes on in, set when its first turn starts there (`routine_session`).
ALTER TABLE routine_runs ADD COLUMN session TEXT;
