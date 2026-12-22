//! What the plans are worth: what the work done on them this month would have cost at API prices, beside what is paid
//! for them. A plan's own use is told in shares of its windows, which say nothing of money.

use crate::App;
use crate::hub::ChatRow;
use protocol::PlanValue;
use protocol::plan::CODEX_PLAN;

/// Whether what `model` used in a turn of `chat` came out of a plan. A Claude account and the Codex login are known to
/// have one once they told how much of it is used, which one on an API key never does.
pub(crate) fn pays(app: &App, chat: &ChatRow, model: &str) -> bool {
    match chat.engine.as_str() {
        "claude" | "script" => app.plan.of(&crate::turn_trouble::start_account(&app.runners.resting, &chat.bot, crate::now_ms())).is_some(),
        "codex" => app.plan.of(CODEX_PLAN).is_some(),
        "codezal" => model.starts_with("opencode-go/"),
        "antigravity" => true,
        _ => false,
    }
}

/// The plans' worth since `month` began, on the whole server.
pub(crate) async fn since(app: &App, month: i64, fee_usd: Option<f64>) -> anyhow::Result<PlanValue> {
    let worth: Option<f64> = sqlx::query_scalar("SELECT SUM(cost_usd) FROM turn_usage WHERE at >= ? AND on_plan = 1").bind(month).fetch_one(&app.hub.read).await?;
    Ok(PlanValue { month_usd: worth.unwrap_or(0.0), fee_usd })
}
