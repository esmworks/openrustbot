-- The chat a skill was loaded in, so the review of that chat (`memory_review.rs`) knows which skills the bot worked
-- with there and can mend one the person corrected. Loads from before this have none.
ALTER TABLE skill_loads ADD COLUMN chat TEXT;
CREATE INDEX skill_loads_chat ON skill_loads (chat, at);
