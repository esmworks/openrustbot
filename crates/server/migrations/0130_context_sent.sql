-- What the chat's agent session was last told of its person's profile and the notes always given to its bot
-- (`turn_context`): the session's id and a digest of the text. A session that saw them as they are now is not told
-- them again; a new session, a change, or a summed-up conversation tells them once more.
ALTER TABLE chats ADD COLUMN context_sent TEXT;
