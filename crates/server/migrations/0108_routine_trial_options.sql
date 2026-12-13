-- What a rehearsal was asked to try besides the routine as it is: another model, the words a past run was given, or
-- one step alone; shown beside the trial so trials can be compared.
ALTER TABLE routine_trials ADD COLUMN model TEXT;
ALTER TABLE routine_trials ADD COLUMN replay TEXT;
ALTER TABLE routine_trials ADD COLUMN step TEXT;
