//! "Allow for 12 hours" on an approval card: the step's rule lets the bot do it without asking until then, and asks
//! again afterwards, for a piece of work that needs the same step many times today but not for good. The rule joins
//! the allow list as the owner's own rules do (`person_rules::with_bot`), so an always-ask or never rule still holds.

use crate::App;
use protocol::CardOption;
use i18n::{Key, Text};

/// How long the rule lets the step through.
pub const HOURS: i64 = 12;

/// The card's choice, for a step whose rule can be kept.
pub(crate) fn option(rule: &str, locale: i18n::Locale) -> CardOption {
    CardOption {
        id: "hours".into(),
        label: Text::from(Key::ApprovalForHours).render(locale),
        description: Some(Text::with(Key::ApprovalForHoursKept, [("rule", rule.to_owned())]).render(locale)),
    }
}

/// Lets `rule` through for the bot from now for [`HOURS`].
pub(crate) async fn keep(app: &App, bot: &str, rule: &str) -> anyhow::Result<()> {
    let until = crate::now_ms() + HOURS * 3_600_000;
    let mut w = app.hub.writer().await;
    sqlx::query("INSERT INTO timed_allows (bot, rule, until) VALUES (?, ?, ?) ON CONFLICT(bot, rule) DO UPDATE SET until = excluded.until")
        .bind(bot)
        .bind(rule)
        .bind(until)
        .execute(&mut *w)
        .await?;
    sqlx::query("DELETE FROM timed_allows WHERE until <= ?").bind(crate::now_ms()).execute(&mut *w).await?;
    Ok(())
}

/// The bot's rules let through for now.
pub(crate) async fn live(app: &App, bot: &str) -> anyhow::Result<Vec<String>> {
    Ok(sqlx::query_scalar("SELECT rule FROM timed_allows WHERE bot = ? AND until > ? ORDER BY rule").bind(bot).bind(crate::now_ms()).fetch_all(&app.hub.read).await?)
}
