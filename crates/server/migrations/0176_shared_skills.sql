-- Skills given to every bot at once: with no owner to all bots on the server, otherwise to all bots of that person.
-- A locked one stands in place of a bot's own of the same name, and is neither changed nor taken away on one bot.
CREATE TABLE shared_skills (
    owner TEXT REFERENCES people(id) ON DELETE CASCADE,
    name TEXT NOT NULL,
    description TEXT NOT NULL,
    body TEXT NOT NULL,
    locked INTEGER NOT NULL DEFAULT 0
);
CREATE UNIQUE INDEX shared_skills_once ON shared_skills (ifnull(owner, ''), name);

-- What the server put into a bot's folder of them, so its own files are told apart from the bot's own skills.
CREATE TABLE bot_shared_skills (
    bot TEXT NOT NULL REFERENCES bots(id) ON DELETE CASCADE,
    name TEXT NOT NULL,
    -- The digest of the SKILL.md as it was written; none while the skill is off for the bot.
    written TEXT,
    locked INTEGER NOT NULL DEFAULT 0,
    -- The bot's own SKILL.md, set aside while a locked one stands in its place.
    kept TEXT,
    -- The bot had this very skill before it was given to all, so it keeps it when it no longer is.
    stays INTEGER NOT NULL DEFAULT 0,
    -- Turned off for this bot alone.
    off INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (bot, name)
);
