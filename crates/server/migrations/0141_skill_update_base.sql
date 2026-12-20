-- The text a skill had when the bot proposed a new text for it, so that accepting the proposal does not overwrite a
-- change the person made to the skill in between.
ALTER TABLE skill_suggestions ADD COLUMN base TEXT;
