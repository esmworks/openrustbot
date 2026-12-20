-- A turn cut for the restart is let go by the drain only once it is settled: once the server has looked that no step
-- began after the cut and has closed the agent. Written unsettled first, so the drain cannot end, and the server
-- stop, between writing the cut down and that look; an unsettled one is not gone on with at the next start.
ALTER TABLE turns_to_resume ADD COLUMN settled INTEGER NOT NULL DEFAULT 1;
