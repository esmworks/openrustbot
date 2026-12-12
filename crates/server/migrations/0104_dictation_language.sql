-- Per person. The language their recordings are written out in, two letters (`tr`); empty is the language the app
-- shows, which is wrong for a person who speaks another one.
ALTER TABLE people ADD COLUMN dictation_language TEXT NOT NULL DEFAULT '';
