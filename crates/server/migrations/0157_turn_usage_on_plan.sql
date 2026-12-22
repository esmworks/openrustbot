-- Whether what a turn used came out of a plan someone pays by the month, rather than being billed by use. Earlier rows
-- say 0, as nothing tells it of them: what the plans are worth is counted from here on.
ALTER TABLE turn_usage ADD COLUMN on_plan INTEGER NOT NULL DEFAULT 0;
