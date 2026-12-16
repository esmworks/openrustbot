-- Rules an approval card let through for some hours ("Allow for 12 hours", `timed_allow`): asked again after `until`.
CREATE TABLE timed_allows (
    bot TEXT NOT NULL REFERENCES bots(id) ON DELETE CASCADE,
    rule TEXT NOT NULL,
    until INTEGER NOT NULL,
    PRIMARY KEY (bot, rule)
);
