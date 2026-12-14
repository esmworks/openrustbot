-- The numbers a routine's checks read at its times, one for each time, so a check can hold when a number moves away
-- from its usual value. `position` is the check's place in the routine's list.
CREATE TABLE routine_readings (
    routine TEXT NOT NULL REFERENCES routines(id) ON DELETE CASCADE,
    position INTEGER NOT NULL,
    slot INTEGER NOT NULL,
    value REAL NOT NULL,
    PRIMARY KEY (routine, position, slot)
);
