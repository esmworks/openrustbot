//! A step's title, once the engine tells it: looked at for what must not leave the bot before it is shown.

use crate::App;
use crate::hub::ChatRow;

pub(crate) async fn titled(app: &App, row: &ChatRow, id: &str, title: &str) -> anyhow::Result<()> {
    let chat = row.id.as_str();
    // A step that carries the bot's private line ran already (full access shows nothing before); the turn
    // stops so it takes no other.
    if crate::canary::leaks(app, &row.bot.id, title).await {
        crate::canary::trip(app, chat, &row.bot.id, crate::canary::Tripped::Step(title.split(':').next().unwrap_or("a step"))).await;
        app.runners.stop(chat).await;
    } else if let Some(key) = crate::canary::trap_reached(app, &row.owner, &crate::canary::addresses_in("Bash", Some(title), &serde_json::Value::Null)).await {
        crate::canary::trip(app, chat, &row.bot.id, crate::canary::Tripped::Key(&key)).await;
        app.runners.stop(chat).await;
    }
    let title = &crate::canary::scrub(title);
    crate::bot_actions::titled(app, row, id, title).await;
    app.hub.tool_title(chat, id, title).await
}
