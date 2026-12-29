-- The teams a person keeps as files (`templates.rs`), each whole as JSON.
CREATE TABLE team_templates (
    id TEXT PRIMARY KEY,
    owner TEXT NOT NULL,
    template TEXT NOT NULL,
    created_at INTEGER NOT NULL
);
CREATE INDEX team_templates_owner ON team_templates(owner);

-- Each making of a team, by the id the app gave it, with what it has made so far: a request sent again after a lost
-- answer goes on from there instead of making a second team.
CREATE TABLE template_runs (
    owner TEXT NOT NULL,
    run TEXT NOT NULL,
    template TEXT NOT NULL,
    -- The team as it is made, its questions answered.
    filled TEXT NOT NULL,
    timezone TEXT NOT NULL,
    -- What was made, by the file's own keys, as one JSON object.
    made TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    PRIMARY KEY (owner, run)
);
