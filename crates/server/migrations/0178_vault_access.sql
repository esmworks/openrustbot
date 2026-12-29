-- Which of a person's vault a bot may use, and a vault of the server's own beside people's.

-- The people who limit a bot to what they give it of their vault. With no line here the bot uses all of it.
CREATE TABLE vault_limits (
    person TEXT NOT NULL REFERENCES people(id) ON DELETE CASCADE,
    bot TEXT NOT NULL REFERENCES bots(id) ON DELETE CASCADE,
    PRIMARY KEY (person, bot)
);

-- One thing of a vault given to one bot: a `key`, `login`, `card`, `contact`, or a password `manager` with all its
-- logins. An item of a person counts in that person's chats only; one of the server's in every chat of the bot.
CREATE TABLE vault_grants (
    kind TEXT NOT NULL,
    item TEXT NOT NULL,
    bot TEXT NOT NULL REFERENCES bots(id) ON DELETE CASCADE,
    granted_by TEXT NOT NULL,
    created_at INTEGER NOT NULL,
    expires_at INTEGER,
    PRIMARY KEY (kind, item, bot)
);

-- Each use of something from a vault: which bot used it, for whom and where. Kept ninety days.
CREATE TABLE vault_uses (
    id INTEGER PRIMARY KEY,
    kind TEXT NOT NULL,
    item TEXT NOT NULL,
    -- Whose vault it was in: a person's id, or `server`.
    owner TEXT NOT NULL,
    name TEXT NOT NULL,
    bot TEXT NOT NULL REFERENCES bots(id) ON DELETE CASCADE,
    person TEXT NOT NULL,
    place TEXT NOT NULL,
    at INTEGER NOT NULL
);
CREATE INDEX vault_uses_owner ON vault_uses(owner, at);
CREATE INDEX vault_uses_at ON vault_uses(at);

-- The server's keys and logins are kept with `server` as their owner, which is no person: the tables are made anew
-- without the reference to people, and a trigger does what its cascade did.
CREATE TABLE vault_keys_new (
    id TEXT PRIMARY KEY,
    -- A person's id, or `server` for a key those who look after the server keep for the bots they give it to.
    owner TEXT NOT NULL,
    -- What the bots call it, like `github`. Unique among the owner's keys.
    name TEXT NOT NULL,
    -- The only origin the key is sent to: `https://api.example.com`.
    origin TEXT NOT NULL,
    -- How it is sent: `bearer` (Authorization: Bearer), `header` (in the header named `param`) or `query` (in the
    -- query parameter named `param`).
    kind TEXT NOT NULL,
    param TEXT,
    -- The key, sealed with the server's secret key and bound to the row's id, owner and origin.
    secret BLOB NOT NULL,
    -- A note for the bots, like what the key may do.
    note TEXT,
    created_at INTEGER NOT NULL,
    last_used_at INTEGER,
    trap INTEGER NOT NULL DEFAULT 0
);
INSERT INTO vault_keys_new (id, owner, name, origin, kind, param, secret, note, created_at, last_used_at, trap)
    SELECT id, owner, name, origin, kind, param, secret, note, created_at, last_used_at, trap FROM vault_keys;
DROP TABLE vault_keys;
ALTER TABLE vault_keys_new RENAME TO vault_keys;
CREATE UNIQUE INDEX vault_keys_name ON vault_keys(owner, name);

CREATE TABLE vault_logins_new (
    id TEXT PRIMARY KEY,
    -- A person's id, or `server`, as with the keys.
    owner TEXT NOT NULL,
    -- The site it is for: a registrable domain like `example.com` (its subdomains too), or a host that has none,
    -- like `localhost`, matched alone.
    site TEXT NOT NULL,
    username TEXT NOT NULL,
    -- The password, sealed with the server's secret key and bound to the row's id, owner and site.
    secret BLOB NOT NULL,
    -- The authenticator (TOTP) secret, sealed apart from the password; none when the site asks for no code.
    totp BLOB,
    -- When to use it, in the person's words.
    note TEXT,
    created_at INTEGER NOT NULL,
    last_used_at INTEGER
);
INSERT INTO vault_logins_new (id, owner, site, username, secret, totp, note, created_at, last_used_at)
    SELECT id, owner, site, username, secret, totp, note, created_at, last_used_at FROM vault_logins;
DROP TABLE vault_logins;
ALTER TABLE vault_logins_new RENAME TO vault_logins;
CREATE UNIQUE INDEX vault_logins_site ON vault_logins(owner, site, username);

CREATE TRIGGER vault_of_person_gone AFTER DELETE ON people BEGIN
    DELETE FROM vault_keys WHERE owner = OLD.id;
    DELETE FROM vault_logins WHERE owner = OLD.id;
END;

-- What is gone from a vault is given to no one.
CREATE TRIGGER vault_key_gone AFTER DELETE ON vault_keys BEGIN DELETE FROM vault_grants WHERE kind = 'key' AND item = OLD.id; END;
CREATE TRIGGER vault_login_gone AFTER DELETE ON vault_logins BEGIN DELETE FROM vault_grants WHERE kind = 'login' AND item = OLD.id; END;
CREATE TRIGGER payment_card_gone AFTER DELETE ON payment_cards BEGIN DELETE FROM vault_grants WHERE kind = 'card' AND item = OLD.id; END;
CREATE TRIGGER contact_details_gone AFTER DELETE ON contact_details BEGIN DELETE FROM vault_grants WHERE kind = 'contact' AND item = OLD.id; END;
CREATE TRIGGER password_manager_gone AFTER DELETE ON password_managers BEGIN DELETE FROM vault_grants WHERE kind = 'manager' AND item = OLD.id; END;
