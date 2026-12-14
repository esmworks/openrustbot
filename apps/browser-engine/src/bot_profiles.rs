//! Each bot's own lasting storage inside the engine's profile: a bot's tabs open in a context keyed by its id, and
//! that context keeps its cookies, logins and site data in `<profile>/bot-<id>`, so a bot stays signed in across
//! runs and never sees another bot's sign-ins. CEF makes a context's profile only in a folder directly inside its
//! `root_cache_path`.

use std::path::PathBuf;
use std::sync::OnceLock;

static ROOT: OnceLock<PathBuf> = OnceLock::new();

pub fn set_root(profile_root: PathBuf) {
    let _ = ROOT.set(profile_root);
}

pub fn folder(bot: &str) -> Option<PathBuf> {
    let safe = !bot.is_empty() && bot.len() <= 128 && bot.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    let folder = ROOT.get()?.join(format!("bot-{bot}"));
    safe.then_some(folder)
}
