-- The live voice a person's calls with their bots speak with: a provider/model and its voice. Empty turns calls off.
ALTER TABLE people ADD COLUMN live_model TEXT NOT NULL DEFAULT '';
ALTER TABLE people ADD COLUMN live_voice TEXT NOT NULL DEFAULT '';
