-- An item that came with a key waits in line before its routine's pre-check looked at it, so that taking the item and
-- its key is one step and a restart between the two loses neither.
ALTER TABLE routine_queue ADD COLUMN unchecked INTEGER NOT NULL DEFAULT 0;
