-- When a person's phones are told while they use a computer that shows their bots' news itself: after so many seconds
-- without a key or the pointer there, or at once (`after_seconds` NULL). A person without a row has the default.
CREATE TABLE push_away (
    person TEXT PRIMARY KEY REFERENCES people(id) ON DELETE CASCADE,
    after_seconds INTEGER
);
