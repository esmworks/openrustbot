-- A rehearsal with several past runs' words tries them one after another in the routine's one trial chat: the
-- rehearsal that is running keeps what starts once it ends.
ALTER TABLE routine_trials ADD COLUMN then_start TEXT;
