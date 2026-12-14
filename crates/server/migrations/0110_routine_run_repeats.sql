-- A routine skipped again for the reason it was last skipped for counts the time on that line, rather than a line
-- each: an hourly routine of a paused bot would otherwise push its real runs out of the kept history.
ALTER TABLE routine_runs ADD COLUMN repeats INTEGER NOT NULL DEFAULT 1;
