-- One bot living on several of its person's servers: `link` is the same words on each of them, made by the first and
-- given to the others by the person's app. It is only told to the bot's owner and opens nothing; a bot without a line
-- is on this server alone.
CREATE TABLE bot_links (
    bot TEXT PRIMARY KEY REFERENCES bots(id) ON DELETE CASCADE,
    link TEXT NOT NULL,
    linked_at INTEGER NOT NULL
);
CREATE INDEX bot_links_link ON bot_links(link);
