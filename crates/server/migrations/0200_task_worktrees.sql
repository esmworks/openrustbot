-- The bots whose every task is worked on in a copy of the project of its own (#165).
CREATE TABLE bot_task_worktrees (
    bot TEXT PRIMARY KEY REFERENCES bots (id) ON DELETE CASCADE
);

-- A task's copy: the git repository it is of, the folder, and the branch the work is on. `task` is no reference: a
-- folder that could not be cleared away with its task must not be forgotten with it.
CREATE TABLE task_worktrees (
    task TEXT PRIMARY KEY,
    -- The project's own checkout, and the folder its repository keeps everything in.
    root TEXT NOT NULL,
    common TEXT NOT NULL,
    path TEXT NOT NULL,
    -- Where in the repository the bot's project folder is; empty for all of it.
    sub TEXT NOT NULL DEFAULT '',
    -- What git keeps of this copy inside `common`, as it was when the copy was made; none until then.
    git_dir TEXT,
    branch TEXT NOT NULL,
    base_branch TEXT NOT NULL,
    base TEXT NOT NULL,
    state TEXT NOT NULL,
    merge_commit TEXT,
    note TEXT,
    at INTEGER NOT NULL
);
