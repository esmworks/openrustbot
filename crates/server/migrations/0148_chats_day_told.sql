-- What a chat's agent session was last told of the person's other chats and open loose ends (`earlier_today`): the
-- session's id and the time, so the next turn tells only what came after, and a new session is told again.
ALTER TABLE chats ADD COLUMN day_told TEXT;
