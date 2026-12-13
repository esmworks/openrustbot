-- Items that came while the routine's previous run still went: calls to its address and items a pre-check let
-- through. Each starts a run of its own once the routine is free, oldest first.
CREATE TABLE routine_queue (
    id INTEGER PRIMARY KEY AUTOINCREMENT,
    routine TEXT NOT NULL REFERENCES routines(id) ON DELETE CASCADE,
    given TEXT NOT NULL,
    at INTEGER NOT NULL
);
CREATE INDEX routine_queue_routine ON routine_queue(routine, id);
