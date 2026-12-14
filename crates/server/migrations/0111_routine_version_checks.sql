-- A version keeps the checks made with no AI before a run, so going back to it brings back when it ran as well as
-- what it did. NULL for a version kept before this.
ALTER TABLE routine_versions ADD COLUMN checks TEXT;
