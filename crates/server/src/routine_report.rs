//! A run made in the routine's own chat writes its report there, where the person does not look each day. Its report
//! is copied into the person's main chat with the bot, with a link to the run's chat, so they read their bot in one
//! place and the routine's chat keeps the whole of the run's work.

use protocol::RoutineSettings;

use crate::App;

/// How much of the report the main chat is given; the link leads to the rest.
const SHOWN: usize = 2000;

/// The main chat's words for a report: the routine's name, the report cut short, and the link to the run's chat.
fn words(name: &str, report: &str, chat: &str, open: &str) -> String {
    let report = report.trim();
    let mut shown: String = report.chars().take(SHOWN).collect();
    if report.chars().count() > SHOWN {
        shown.push('…');
    }
    format!("**{name}**\n\n{shown}\n\n[{open}](openrustbot://chat/{chat})")
}

/// Copies a run's report into the person's main chat with the bot, when the run was made in another chat.
pub async fn copy_to_main(app: &App, run: &str) {
    if let Err(e) = copy(app, run).await {
        tracing::warn!(run, "cannot copy a routine's report into the main chat: {e:#}");
    }
}

async fn copy(app: &App, run: &str) -> anyhow::Result<()> {
    let row: Option<(String, String, String, String, String, Option<String>)> = sqlx::query_as(
        "SELECT o.owner, o.bot, o.name, o.settings, COALESCE(r.chat, o.chat), (SELECT output FROM routine_step_runs s WHERE s.run = r.id
         AND s.status = 'done' AND s.output IS NOT NULL ORDER BY s.position DESC LIMIT 1)
         FROM routine_runs r JOIN routines o ON o.id = r.routine WHERE r.id = ?",
    )
    .bind(run)
    .fetch_optional(&app.hub.read)
    .await?;
    let Some((owner, bot, name, settings, chat, Some(report))) = row else { return Ok(()) };
    if report.trim().is_empty() {
        return Ok(());
    }
    // A report that goes to a chat app's channel is read there.
    let settings: RoutineSettings = serde_json::from_str(&settings).unwrap_or_default();
    if settings.send_to.is_some() {
        return Ok(());
    }
    let Some(main) = app.hub.main_chat(&owner, &bot).await? else { return Ok(()) };
    if main == chat {
        return Ok(());
    }
    let Some((_, bot)) = app.hub.bot(&bot).await? else { return Ok(()) };
    let open = i18n::Text::from(i18n::Key::RoutineReportOpenRun).render(app.locale_of(&owner));
    app.hub.add_bot_message(&main, &bot, &words(&name, &report, &chat, &open)).await?;
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_report_is_cut_and_leads_to_its_run() {
        let said = super::words("Sabah", &"a".repeat(2100), "c-1", "Çalışmayı aç");
        assert!(said.starts_with("**Sabah**\n\n") && said.contains("a…\n\n") && said.ends_with("[Çalışmayı aç](openrustbot://chat/c-1)"), "{said}");
    }
}
