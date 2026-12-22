-- The run that last went over the whole week of the person's work rather than what came since the one before it
-- (`work_finder.rs`). One each week does; it counts once it is done, so a run that failed leaves it to the next.
ALTER TABLE people ADD COLUMN work_sweep TEXT;
