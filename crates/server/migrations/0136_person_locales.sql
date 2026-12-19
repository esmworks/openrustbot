-- The language each person's app last asked for, so bots write in it from the server's start: kept only in memory,
-- it was gone after a restart until the person's app asked again, and a routine run or another bot's message then
-- went out in whatever language its notes were in.
CREATE TABLE IF NOT EXISTS person_locales (
    person TEXT PRIMARY KEY REFERENCES people(id) ON DELETE CASCADE,
    locale TEXT NOT NULL
);
