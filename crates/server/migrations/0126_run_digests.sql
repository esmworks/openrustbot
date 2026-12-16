-- What routine runs that went on in sessions of their own reported, for the chat's own session, which saw none of
-- them (`routine_session`): a JSON array of short texts, oldest first, told with its next turn and then cleared.
ALTER TABLE chats ADD COLUMN run_digests TEXT;
