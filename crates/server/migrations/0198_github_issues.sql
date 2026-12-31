-- The GitHub repositories whose issues come onto a person's board, each worked on by one of their bots (#158).
-- `since` and `etag` are where the reading stands; `backfill` is the next page of the issues that were open already,
-- while those are being brought in.
CREATE TABLE github_repos (
    id TEXT PRIMARY KEY,
    person TEXT NOT NULL REFERENCES people(id) ON DELETE CASCADE,
    bot TEXT NOT NULL REFERENCES bots(id) ON DELETE CASCADE,
    connection TEXT REFERENCES connections(id) ON DELETE SET NULL,
    repo INTEGER NOT NULL,
    name TEXT NOT NULL,
    labels TEXT NOT NULL DEFAULT '[]',
    start INTEGER NOT NULL DEFAULT 0,
    close INTEGER NOT NULL DEFAULT 1,
    report INTEGER NOT NULL DEFAULT 0,
    merged_done INTEGER NOT NULL DEFAULT 1,
    enabled INTEGER NOT NULL DEFAULT 1,
    -- What GitHub signs its calls with, sealed and bound to this row; none while it is only asked.
    secret BLOB,
    since TEXT NOT NULL,
    etag TEXT,
    backfill INTEGER,
    polled_at INTEGER,
    next_at INTEGER NOT NULL DEFAULT 0,
    failures INTEGER NOT NULL DEFAULT 0,
    problem TEXT,
    detail TEXT,
    created_at INTEGER NOT NULL,
    UNIQUE (person, repo)
);
CREATE INDEX github_repos_bot ON github_repos(bot);

-- The task an issue became. It stands by itself: a task deleted keeps its row here, so the issue does not come back,
-- and so does a repository taken off the board and put on again. `told` says its task's being done was dealt with.
CREATE TABLE github_issues (
    person TEXT NOT NULL REFERENCES people(id) ON DELETE CASCADE,
    repo INTEGER NOT NULL,
    number INTEGER NOT NULL,
    task TEXT NOT NULL,
    name TEXT NOT NULL,
    open INTEGER NOT NULL,
    updated TEXT NOT NULL,
    started_at INTEGER,
    commented INTEGER NOT NULL DEFAULT 0,
    told INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (person, repo, number)
);
CREATE UNIQUE INDEX github_issues_task ON github_issues(task);

-- The pull requests that name such an issue. `acted` says a merged one's task was dealt with.
CREATE TABLE github_pulls (
    person TEXT NOT NULL,
    repo INTEGER NOT NULL,
    issue INTEGER NOT NULL,
    number INTEGER NOT NULL,
    title TEXT NOT NULL,
    branch TEXT NOT NULL,
    state TEXT NOT NULL,
    draft INTEGER NOT NULL,
    updated TEXT NOT NULL,
    acted INTEGER NOT NULL DEFAULT 0,
    PRIMARY KEY (person, repo, issue, number),
    FOREIGN KEY (person, repo, issue) REFERENCES github_issues(person, repo, number) ON DELETE CASCADE
);

-- What GitHub is still to be told: one comment on an issue, then that it is closed. `begun` is set before the comment
-- goes out, so that after a crash GitHub is asked whether it arrived.
CREATE TABLE github_outbox (
    id TEXT PRIMARY KEY,
    person TEXT NOT NULL,
    repo INTEGER NOT NULL,
    issue INTEGER NOT NULL,
    body TEXT NOT NULL,
    begun INTEGER NOT NULL DEFAULT 0,
    commented INTEGER NOT NULL DEFAULT 0,
    state TEXT NOT NULL DEFAULT 'waiting',
    error TEXT,
    tries INTEGER NOT NULL DEFAULT 0,
    next_at INTEGER NOT NULL DEFAULT 0,
    created_at INTEGER NOT NULL,
    FOREIGN KEY (person, repo, issue) REFERENCES github_issues(person, repo, number) ON DELETE CASCADE
);
CREATE INDEX github_outbox_issue ON github_outbox(person, repo, issue);
CREATE UNIQUE INDEX github_outbox_waiting ON github_outbox(person, repo, issue) WHERE state = 'waiting';

-- GitHub's calls that were taken, by the id it gives each.
CREATE TABLE github_deliveries (
    repo TEXT NOT NULL REFERENCES github_repos(id) ON DELETE CASCADE,
    delivery TEXT NOT NULL,
    at INTEGER NOT NULL,
    PRIMARY KEY (repo, delivery)
);

-- A comment that tells what happened on GitHub, written by neither the person nor a bot.
ALTER TABLE task_comments ADD COLUMN github INTEGER NOT NULL DEFAULT 0;
