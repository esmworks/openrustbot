-- What a person hears of, by what it is about: for all their bots (`bot` NULL) or as an exception for one. What has no
-- row is told.
CREATE TABLE push_kinds (
    person TEXT NOT NULL REFERENCES people(id) ON DELETE CASCADE,
    bot TEXT REFERENCES bots(id) ON DELETE CASCADE,
    kind TEXT NOT NULL,
    told INTEGER NOT NULL
);
CREATE UNIQUE INDEX push_kinds_one ON push_kinds(person, COALESCE(bot, ''), kind);
