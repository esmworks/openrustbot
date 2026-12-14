-- How often a run went back to an earlier step, so a loop of steps ends; and the change the person asked for at an
-- approval, which the bot step that does its work again takes.
ALTER TABLE routine_runs ADD COLUMN backs INTEGER NOT NULL DEFAULT 0;
ALTER TABLE routine_runs ADD COLUMN change TEXT;
-- A failed run is taken up again by itself once, when what failed passes on its own; its time is resume_at.
ALTER TABLE routine_runs ADD COLUMN retried INTEGER NOT NULL DEFAULT 0;
