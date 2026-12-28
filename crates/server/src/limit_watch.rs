//! An account at its limit may answer before the time its provider named: the person moves to a larger plan, or the
//! provider starts the window over early. So the plan of an account that work waits for is asked for again, after
//! fifteen minutes, half an hour more and then every hour, and an account the plan shows room on again rests no more.
//! What waited for it goes on then, not at the time named first, which for a weekly limit may be days off.
//!
//! An account is freed only by what its plan says of the window that was full ([`crate::turn_trouble::Resting::heard`]).
//! A plan that cannot be read, or that tells no such window, frees nothing. The messages people wrote wait in their
//! chat's runner, which weighs them again every minute; the rest is woken here.

use crate::App;
use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

/// How often it is looked whether an account is to be asked for.
const LOOK_EVERY: Duration = Duration::from_secs(60);
const MINUTE: i64 = 60_000;

/// How long after the `asked`th question an account is asked for again.
fn next_after(asked: u32) -> i64 {
    match asked {
        0 => 15 * MINUTE,
        1 => 30 * MINUTE,
        _ => 60 * MINUTE,
    }
}

/// Asks for the plans of the accounts work waits for, until the server stops.
pub fn spawn(app: Arc<App>) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        let mut due = Due::default();
        loop {
            tokio::time::sleep(LOOK_EVERY).await;
            let waited = match waited_for(&app).await {
                Ok(waited) => waited,
                Err(e) => {
                    tracing::warn!("cannot read which AI accounts work waits for: {e:#}");
                    continue;
                }
            };
            for (engine, account) in due.take(waited, crate::now_ms()) {
                tracing::debug!(engine, account, "asking whether an AI account at its limit may answer again");
                app.plan.refresh_on(&app, &engine, &account, None).await;
            }
        }
    })
}

/// When each account that is waited for is asked for next, and how often it was.
#[derive(Default)]
struct Due(HashMap<(String, String), (u32, i64)>);

impl Due {
    /// Of the accounts waited for at `now`, those to ask for; one no longer waited for starts anew the next time.
    fn take(&mut self, waited: Vec<(String, String)>, now: i64) -> Vec<(String, String)> {
        self.0.retain(|key, _| waited.contains(key));
        let mut out = vec![];
        for key in waited {
            let (asked, at) = self.0.entry(key.clone()).or_insert((0, now + next_after(0)));
            if *at <= now {
                *asked += 1;
                *at = now + next_after(*asked);
                out.push(key);
            }
        }
        out
    }
}

/// The accounts that rest until a time their provider named, and those of the bots whose work is kept until their plan
/// has room, each with its engine.
async fn waited_for(app: &App) -> anyhow::Result<Vec<(String, String)>> {
    let mut out: Vec<(String, String)> = vec![];
    let mut add = |engine: &str, account: &str| {
        if !out.iter().any(|(e, a)| e == engine && a == account) {
            out.push((engine.to_owned(), account.to_owned()));
        }
    };
    let resting = app.runners.resting.named(crate::now_ms());
    if !resting.is_empty() {
        for engine in ["claude", "antigravity", "codex", "opencode"] {
            if let Some(own) = protocol::plan::own_account(engine).filter(|own| resting.iter().any(|r| r == own)) {
                add(engine, own);
            }
        }
        for a in crate::ai_accounts::list(app).await?.iter().filter(|a| resting.contains(&a.id)) {
            add(&a.kind, &a.id);
        }
    }
    let chats: Vec<String> = sqlx::query_scalar("SELECT DISTINCT chat FROM parked_turns").fetch_all(&app.hub.read).await?;
    for chat in chats {
        let Some(chat) = app.hub.chat(&chat).await? else { continue };
        if protocol::plan::own_account(&chat.engine).is_some() {
            crate::turn_trouble::chain(&chat.engine, &chat.bot).iter().for_each(|a| add(&chat.engine, a));
        }
    }
    Ok(out)
}

/// What `account`'s plan says now, `whole` when all of it was told: an account it shows room on is freed, and the work
/// kept until a plan has room is weighed again.
pub(crate) fn heard(app: &App, account: &str, plan: &protocol::plan::PlanUsage, whole: bool) {
    let freed = app.runners.resting.heard(account, plan, whole, crate::now_ms());
    if whole {
        app.plan.told.send_modify(|n| *n = n.wrapping_add(1));
    }
    if freed && let Some(app) = app.runners.app() {
        tracing::info!(account, "an AI account has room again before its limit was to lift");
        let account = account.to_owned();
        tokio::spawn(async move {
            if let Err(e) = crate::routine_retry::freed(&app, &account).await {
                tracing::warn!("cannot take up the runs that waited for an AI account: {e:#}");
            }
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_account_is_asked_for_less_and_less_often_while_it_is_waited_for() {
        let key = || vec![("claude".to_owned(), "default".to_owned())];
        let mut due = Due::default();
        let mut asked = vec![];
        for minute in 0..=170 {
            if !due.take(key(), minute * MINUTE).is_empty() {
                asked.push(minute);
            }
        }
        assert_eq!(asked, [15, 45, 105, 165]);
        // Free for a while, it is asked for soon again the next time it rests.
        assert!(due.take(vec![], 171 * MINUTE).is_empty());
        assert!(due.take(key(), 172 * MINUTE).is_empty());
        assert!(!due.take(key(), 187 * MINUTE).is_empty());
    }
}
