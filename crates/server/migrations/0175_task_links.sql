-- Work broken down on the board: a task can be part of another, and can wait for others before its bot starts on it.
ALTER TABLE tasks ADD COLUMN parent TEXT REFERENCES tasks(id) ON DELETE SET NULL;
CREATE INDEX tasks_by_parent ON tasks(parent);
-- Its bot was to start on it, but it waited for other tasks: it starts when the last of them is done. A task nobody
-- asked to start (one a bot opened while it worked on a task) stays 0 and waits for the person as before.
ALTER TABLE tasks ADD COLUMN put_off INTEGER NOT NULL DEFAULT 0;

CREATE TABLE task_needs (
    task TEXT NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
    -- Has to be done before `task` starts by itself.
    needs TEXT NOT NULL REFERENCES tasks(id) ON DELETE CASCADE,
    PRIMARY KEY (task, needs)
) WITHOUT ROWID;
CREATE INDEX task_needs_by_need ON task_needs(needs);
