-- When a routine's bot was asked, at the end of a run, whether part of its work could run as a command: once in the
-- routine's life, kept here because its old runs are pruned and a count of them would ask again.
ALTER TABLE routines ADD COLUMN command_offered_at INTEGER;
