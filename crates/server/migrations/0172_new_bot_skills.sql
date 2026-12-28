-- The skills a person gives to each new bot of theirs: the bot a skill is taken from as it is when the new bot is made,
-- and its words as they were when it was chosen, for when that bot no longer has it.
CREATE TABLE new_bot_skills (
    owner TEXT NOT NULL REFERENCES people(id) ON DELETE CASCADE,
    name TEXT NOT NULL,
    bot TEXT NOT NULL,
    description TEXT NOT NULL,
    body TEXT NOT NULL,
    PRIMARY KEY (owner, name)
);
