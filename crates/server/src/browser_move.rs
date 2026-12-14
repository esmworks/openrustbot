//! When a site turns a bot's headless browser away on the desktop app's own server, the bot moves to the Chrome on its
//! computer: a browser with a window, which sites take for a person's more readily. The page is opened there at once,
//! in the same step, so the bot reads it as if nothing had happened; its sign-ins go along, as cookies are shared
//! through its profile's jar (`browser_sync`), though what a site keeps in the page's own storage does not.
//!
//! The move lasts while the bot keeps browsing there and a while after, so the next site it opens wakes nothing new;
//! then it is back on the headless browser. It is never kept across a restart, so one hard site does not tie a bot to
//! its computer for good, and it is made at most once while it lasts.

use crate::App;
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// How long a bot stays on its computer's Chrome after its last step there.
const STAY: Duration = Duration::from_secs(30 * 60);

/// The bots on their computer's Chrome, with the time of their last step there.
#[derive(Default)]
pub struct Moved(Mutex<HashMap<String, Instant>>);

impl Moved {
    fn bots(&self) -> std::sync::MutexGuard<'_, HashMap<String, Instant>> {
        let mut bots = self.0.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        bots.retain(|_, last| last.elapsed() < STAY);
        bots
    }

    /// Whether the bot browses on its computer's Chrome now.
    pub(crate) fn holds(&self, bot: &str) -> bool {
        self.bots().contains_key(bot)
    }

    /// A step on the computer's Chrome: the move lasts from here.
    pub(crate) fn keep(&self, bot: &str) {
        if let Some(last) = self.bots().get_mut(bot) {
            *last = Instant::now();
        }
    }

    pub(crate) fn start(&self, bot: &str) {
        self.bots().insert(bot.to_owned(), Instant::now());
    }

    fn end(&self, bot: &str) {
        self.bots().remove(bot);
    }
}

/// What the bot is told after a step whose page a site refused to the headless browser: the page as the computer's
/// Chrome opened it, when the bot has one to move to and the step only opened or read the page. A step that clicked or
/// typed is not taken again elsewhere, where a form could be sent twice: the bot is told to read the page, which
/// moves. The step's own answer otherwise.
pub(crate) async fn after_step(app: &App, bot: &str, step: &str, done: anyhow::Result<String>) -> anyhow::Result<String> {
    let Ok(text) = done else { return done };
    if !app.config.local {
        return Ok(text);
    }
    let Some(url) = app.browsers.turned_away(bot).await else { return Ok(text) };
    if app.browsers.moved.holds(bot) || !crate::computer::browser_link::could_use(app, bot).await {
        return Ok(text);
    }
    if !matches!(step, "browser_open" | "browser_read") {
        return Ok(format!("{text}\n\n{}", read_to_move()));
    }
    tracing::info!(bot, "a site turned the headless browser away; the bot goes on in its computer's Chrome");
    app.browsers.moved.start(bot);
    match crate::browser_tools::reopen(app, bot, &url).await {
        Ok(read) => Ok(format!("{}\n\n{read}", moved_note())),
        Err(e) => {
            app.browsers.moved.end(bot);
            Ok(format!("{text}\n\nThe page could not be opened in the Chrome on your computer either: {e:#}"))
        }
    }
}

fn read_to_move() -> &'static str {
    "This site turned your headless browser away. Call browser_read to have the page opened again in the Chrome on \
     your own computer, which sites take for a person's more readily: it opens the address afresh, so what you typed \
     or sent here does not go along. Do not repeat a step that sent something before you read the page there."
}

fn moved_note() -> &'static str {
    "[moved-to-computer] This site turned your headless browser away, so the page was opened again in the Chrome on \
     your own computer, which sites take for a person's browser more readily. Your browser steps go there for now; go \
     on from this read."
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_move_lasts_while_it_is_used_and_ends_when_asked() {
        let moved = Moved::default();
        assert!(!moved.holds("a"));
        moved.keep("a");
        assert!(!moved.holds("a"), "a step there does not start a move");
        moved.start("a");
        assert!(moved.holds("a") && !moved.holds("b"));
        moved.0.lock().unwrap().insert("a".into(), Instant::now() - STAY);
        assert!(!moved.holds("a"), "a move not used for a while is over");
        moved.start("a");
        moved.end("a");
        assert!(!moved.holds("a"));
    }

    #[test]
    fn the_note_says_where_the_page_is_now() {
        assert!(moved_note().starts_with("[moved-to-computer]"));
        assert!(moved_note().contains("Chrome on your own computer"));
    }
}
