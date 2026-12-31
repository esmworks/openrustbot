-- The commands that check a bot's work on a task, as its owner set them (`task_checks`).
CREATE TABLE bot_task_checks (
    bot TEXT PRIMARY KEY REFERENCES bots (id) ON DELETE CASCADE,
    rule TEXT NOT NULL
);

-- Each time they ran for a task, with what every command gave.
CREATE TABLE task_check_runs (
    id TEXT PRIMARY KEY,
    task TEXT NOT NULL REFERENCES tasks (id) ON DELETE CASCADE,
    state TEXT NOT NULL,
    started_by TEXT NOT NULL,
    fix INTEGER NOT NULL DEFAULT 0,
    at INTEGER NOT NULL,
    ended_at INTEGER,
    base TEXT,
    changes TEXT,
    note TEXT,
    results TEXT NOT NULL DEFAULT '[]',
    overridden_at INTEGER
);
CREATE INDEX task_check_runs_task ON task_check_runs (task, at);

-- How many times the bot was sent back by itself to mend what a check found, since a person last started the work.
ALTER TABLE tasks ADD COLUMN check_fixes INTEGER NOT NULL DEFAULT 0;
