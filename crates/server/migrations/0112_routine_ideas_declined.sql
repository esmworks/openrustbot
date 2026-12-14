-- Words the person said not to make a routine of, for one bot: the day never offers them again.
CREATE TABLE routine_ideas_declined (
    person TEXT NOT NULL,
    bot TEXT NOT NULL,
    words TEXT NOT NULL,
    at INTEGER NOT NULL,
    PRIMARY KEY (person, bot, words)
);
