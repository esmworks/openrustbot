-- A step the approval model of a bot that decides by itself let through ('judged') is written down as such. SQLite
-- cannot change a column's check, so the table is made again with the lines it holds.
CREATE TABLE bot_actions_new (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    at INTEGER NOT NULL,
    bot TEXT NOT NULL REFERENCES bots(id) ON DELETE CASCADE,
    chat TEXT,
    -- The engine's id of the step, so the title it gets after it started can be written beside it.
    step TEXT,
    tool TEXT NOT NULL,
    what TEXT,
    how TEXT NOT NULL CHECK (how IN ('free', 'rule', 'judged', 'answer', 'refused', 'blocked')),
    rule TEXT,
    by_person TEXT,
    by_name TEXT
);
INSERT INTO bot_actions_new (id, at, bot, chat, step, tool, what, how, rule, by_person, by_name)
    SELECT id, at, bot, chat, step, tool, what, how, rule, by_person, by_name FROM bot_actions;
DROP TABLE bot_actions;
ALTER TABLE bot_actions_new RENAME TO bot_actions;
CREATE INDEX bot_actions_bot ON bot_actions (bot, id);
CREATE INDEX bot_actions_at ON bot_actions (at);
-- A step's title is written beside the line its start wrote, found by the chat and the engine's id of the step.
CREATE INDEX bot_actions_step ON bot_actions (chat, step) WHERE step IS NOT NULL;
