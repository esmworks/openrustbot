//! Whether this server has work that goes on with nobody looking at it. The desktop app keeps its own server
//! running behind a window that shows another server only for such work (`protocol::ONLY_WITH_WORK_ARG`).

use crate::App;

/// Whether anything here runs on its own: a routine that is on (its schedule, page watch, webhook or mail
/// trigger), a routine run waiting to go on, an event a script wrote down, a bot's open follow-up, a Telegram, Slack, Discord or Teams link that
/// is listened to, or an openrustbot.com link that phones and other people reach this server through.
pub async fn has_work(app: &App) -> anyhow::Result<bool> {
    // What a script left while no server ran is work of its own.
    if crate::trigger_spool::waiting(&app.config.data_dir) > 0 {
        return Ok(true);
    }
    let runnable = crate::routines::RUNNABLE;
    let found: bool = sqlx::query_scalar(&format!(
        "SELECT EXISTS (SELECT 1 FROM routines WHERE enabled = 1 AND {runnable})
             OR EXISTS (SELECT 1 FROM routine_runs WHERE status = 'waiting')
             OR EXISTS (SELECT 1 FROM followups WHERE status = 'open')
             OR EXISTS (SELECT 1 FROM telegram_links)
             OR EXISTS (SELECT 1 FROM chat_app_links)
             OR EXISTS (SELECT 1 FROM account_link)"
    ))
    .fetch_one(&app.hub.read)
    .await?;
    Ok(found)
}
