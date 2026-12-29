-- Where a bot's turn goes, in order, when its own accounts cannot answer it (`fallback_chain.rs`), as one JSON text.
CREATE TABLE bot_fallbacks (
    bot TEXT PRIMARY KEY REFERENCES bots(id) ON DELETE CASCADE,
    targets TEXT NOT NULL
);
