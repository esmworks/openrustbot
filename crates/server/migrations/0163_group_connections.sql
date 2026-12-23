-- The connections of its owner that a group chat's bots may use while other people are in it. None until the owner
-- opens one: whoever is in the chat can ask a bot for what an opened connection holds.
CREATE TABLE group_chat_connections (
    chat TEXT NOT NULL REFERENCES chats(id) ON DELETE CASCADE,
    connection TEXT NOT NULL REFERENCES connections(id) ON DELETE CASCADE,
    -- The tools (`mcp__<slug>__<name>`) the owner allowed always on a card of this chat, as a JSON list.
    allowed TEXT NOT NULL DEFAULT '[]',
    PRIMARY KEY (chat, connection)
);
CREATE INDEX group_chat_connections_by_connection ON group_chat_connections(connection);
