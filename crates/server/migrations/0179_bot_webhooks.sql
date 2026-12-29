-- Web addresses of a bot, as many as it needs: each with its own secret, filter and history. A call starts a run of the
-- routine the address belongs to, so what holds a run that outside words started holds here too.
CREATE TABLE bot_webhooks (
    id TEXT PRIMARY KEY,
    bot TEXT NOT NULL REFERENCES bots(id) ON DELETE CASCADE,
    routine TEXT NOT NULL REFERENCES routines(id) ON DELETE CASCADE,
    owner TEXT NOT NULL REFERENCES people(id) ON DELETE CASCADE,
    label TEXT NOT NULL,
    -- SHA-256 of the secret part of the address, which is shown once and not kept.
    token TEXT NOT NULL,
    -- What its sender signs calls with, sealed and bound to this row; none when calls come unsigned.
    secret BLOB,
    filter TEXT,
    enabled INTEGER NOT NULL DEFAULT 1,
    created_at INTEGER NOT NULL
);
CREATE INDEX bot_webhooks_bot ON bot_webhooks(bot);
CREATE INDEX bot_webhooks_routine ON bot_webhooks(routine);

-- The calls an address got and what came of each; never what a call said. `delivery` is what tells a call from the
-- same one sent again.
CREATE TABLE bot_webhook_calls (
    id INTEGER PRIMARY KEY,
    webhook TEXT NOT NULL REFERENCES bot_webhooks(id) ON DELETE CASCADE,
    at INTEGER NOT NULL,
    outcome TEXT NOT NULL,
    event TEXT,
    delivery TEXT,
    run TEXT
);
CREATE INDEX bot_webhook_calls_webhook ON bot_webhook_calls(webhook, id);
CREATE UNIQUE INDEX bot_webhook_calls_delivery ON bot_webhook_calls(webhook, delivery) WHERE delivery IS NOT NULL;
