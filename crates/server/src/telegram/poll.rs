//! Reading a connected bot's updates from Telegram by long polling, one task per bot: each update is taken in turn
//! and the link's cursor moves past it once it is, so an update is read again after a stop or a fault that passes.

use super::{CallError, Client, handle, load, set};
use crate::App;
use serde_json::json;
use std::sync::Arc;
use std::time::Duration;

/// How long Telegram holds a `getUpdates` request open while nothing comes.
const POLL_SECS: u64 = 50;
/// How many times a message that could not be taken is read again, a few seconds apart, before it is left: a fault
/// that passes (a busy database) must not lose the person's words, and one that does not must not hold the rest.
const UPDATE_TRIES: u32 = 3;
const UPDATE_AGAIN_SECS: u64 = 5;

/// Reads `bot`'s updates until the server stops, the link goes, or Telegram refuses its token.
pub(super) async fn poll(app: Arc<App>, bot: String) {
    let mut stopping = app.stopping.subscribe();
    let mut backoff = 1;
    let mut unreached = 0;
    let mut ask_at_once = false;
    // The update that could not be taken, and how many times it was tried.
    let mut failing: Option<(i64, u32)> = None;
    loop {
        if *stopping.borrow() {
            return;
        }
        let link = match load(&app, &bot).await {
            Ok(Some(link)) => link,
            // Disconnected, or the bot deleted.
            Ok(None) => return,
            // The database busy for a moment: read again, rather than stop listening until the server restarts.
            Err(e) => {
                tracing::warn!(bot, "cannot read the Telegram link, reading again: {e:#}");
                backoff = (backoff * 2).min(60);
                if crate::chatapp::nap(&mut stopping, backoff).await {
                    return;
                }
                continue;
            }
        };
        let client = Client::new(&app, &link.token);
        // After a try that did not reach Telegram, an answer at once tells that it is back. Not after another program's
        // conflict: a poll that does not wait meets none, and would take back a warning that still holds.
        let held = if ask_at_once { 0 } else { POLL_SECS };
        let asked = json!({ "offset": link.cursor, "timeout": held, "allowed_updates": ["message", "callback_query"] });
        let got = tokio::select! {
            got = client.call("getUpdates", asked, Duration::from_secs(POLL_SECS + 15)) => got,
            _ = crate::stopped(&mut stopping) => return,
        };
        ask_at_once = matches!(got, Err(CallError::Other(_)));
        let wait = match got {
            Ok(updates) => {
                (backoff, unreached) = (1, 0);
                if link.error.is_some() {
                    set(&app, &bot, "error", None).await;
                }
                let mut again = false;
                for update in updates.as_array().into_iter().flatten() {
                    let Some(id) = update["update_id"].as_i64() else { continue };
                    if let Err(e) = handle(&app, &bot, &client, update).await {
                        let tries = match failing {
                            Some((at, n)) if at == id => n + 1,
                            _ => 1,
                        };
                        if tries < UPDATE_TRIES {
                            // Not kept: it is read again with the ones after it, and its nonce keeps a turn it
                            // started from starting twice.
                            tracing::warn!(bot, "cannot take a Telegram message yet, reading it again: {e:#}");
                            failing = Some((id, tries));
                            again = true;
                            break;
                        }
                        tracing::warn!(bot, "cannot take a Telegram message after {tries} tries; it is left: {e:#}");
                    }
                    failing = None;
                    // Kept once handled: an update cut short by a stop is read again, and its nonce keeps it from
                    // starting a second turn.
                    let mut w = app.hub.writer().await;
                    let _ = sqlx::query("UPDATE telegram_links SET cursor = MAX(cursor, ?) WHERE bot = ?").bind(id + 1).bind(&bot).execute(&mut *w).await;
                }
                if !again {
                    continue;
                }
                UPDATE_AGAIN_SECS
            }
            Err(CallError::Gone(why)) => {
                tracing::warn!(bot, "Telegram refused the bot's token: {why}");
                set(&app, &bot, "error", Some(&format!("Telegram refused the token: {why}"))).await;
                return;
            }
            Err(CallError::Wait(s)) => s,
            Err(CallError::Conflict(why)) => {
                set(&app, &bot, "error", Some(&format!("Another program reads this Telegram bot's messages: {why}"))).await;
                30
            }
            Err(CallError::Other(why)) => {
                tracing::debug!(bot, "cannot reach Telegram: {why}");
                unreached += 1;
                if let Some(said) = crate::chatapp_outage::shown("Telegram", unreached, &why).filter(|s| link.error.as_ref() != Some(s)) {
                    set(&app, &bot, "error", Some(&said)).await;
                }
                backoff = (backoff * 2).min(60);
                backoff
            }
        };
        tokio::select! {
            _ = tokio::time::sleep(Duration::from_secs(wait)) => {}
            _ = crate::stopped(&mut stopping) => return,
        }
    }
}
