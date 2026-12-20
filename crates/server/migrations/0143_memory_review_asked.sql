-- The newest comment on a board task a review was asked for, so a review that fails is not asked for again after
-- every turn of the task's chat, but only for a newer comment (`memory_review::task_turn_ended`).
ALTER TABLE memory_reviews ADD COLUMN asked_until INTEGER NOT NULL DEFAULT 0;
