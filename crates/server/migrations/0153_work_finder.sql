-- The routine that follows the person's work for them (`work_finder.rs`): made when they switch it on in the settings,
-- and switched off and on there. None: never switched on, or its routine was deleted.
ALTER TABLE people ADD COLUMN work_finder TEXT;

-- Where an alert comes from, in a few words ("Mail from Ayşe"), and how the person closed it: `done`, or `unwanted`
-- when they want none like it. A closed one is kept a while, so the next runs do not raise the same matter again.
ALTER TABLE routine_alerts ADD COLUMN source TEXT;
ALTER TABLE routine_alerts ADD COLUMN closed TEXT CHECK (closed IN ('done', 'unwanted'));
ALTER TABLE routine_alerts ADD COLUMN closed_at INTEGER;
