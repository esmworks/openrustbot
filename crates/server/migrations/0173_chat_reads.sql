-- How far each person has read each chat, on whichever of their devices: `at` is the time of the last message they saw.
CREATE TABLE chat_reads (
    person TEXT NOT NULL REFERENCES people(id) ON DELETE CASCADE,
    chat TEXT NOT NULL REFERENCES chats(id) ON DELETE CASCADE,
    at INTEGER NOT NULL,
    PRIMARY KEY (person, chat)
);
CREATE INDEX chat_reads_by_chat ON chat_reads(chat);
