-- The language each of a person's devices asks in. Kept for the person alone, a phone in Turkish and a browser in
-- English changed it back and forth with nearly every request. Each device's own language rarely changes, so a row
-- is written only when it does; the person's language is that of the device they used last, and a phone is sent
-- its notices in its own language. `device` is a device session's id, or `key:<person>` for the access key.
-- `person_locales` stays as what a server that ran before this still knows of the people who have no row here yet.
CREATE TABLE IF NOT EXISTS device_locales (
    device TEXT PRIMARY KEY,
    person TEXT NOT NULL REFERENCES people(id) ON DELETE CASCADE,
    locale TEXT NOT NULL,
    seen_at INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS device_locales_person ON device_locales(person);
