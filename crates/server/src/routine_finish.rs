//! A routine whose work is done switches itself off (`routine_finish`): "tell me when the parcel arrives, then stop"
//! no longer runs on after the parcel came. Only the routine's own run can do it; the runs stay in its history, the
//! person is told why in the routine's chat, and switching it on again runs it as before.

use crate::App;
use crate::mcp::{Caller, Tool};
use anyhow::bail;
use i18n::{Key, Text};
use serde_json::{Value, json};

pub const NAME: &str = "routine_finish";
const REASON_MAX: usize = 300;

pub fn tool() -> Tool {
    Tool {
        name: NAME,
        description: "Only in a routine's run: switch the routine off for good because what it was for is done (the \
                      parcel came, the deadline passed, the person got their answer). Give the reason in one line; the \
                      person is told it and can switch the routine on again. Do not use it for a run that merely found \
                      nothing new: that routine still has work to do.",
        input_schema: json!({
            "type": "object",
            "properties": { "reason": { "type": "string", "description": "Why its work is done, in one line." } },
            "required": ["reason"]
        }),
    }
}

/// `routine_finish`: switches off the routine whose run this turn answers.
pub async fn call(app: &App, caller: &Caller, args: &Value) -> anyhow::Result<String> {
    let reason = args.get("reason").and_then(Value::as_str).map(|r| engine::unseen::clean(r).replace(['\r', '\n'], " ")).unwrap_or_default();
    let reason: String = reason.trim().chars().take(REASON_MAX).collect();
    if reason.is_empty() {
        bail!("Give the reason the routine's work is done.");
    }
    let Some(run) = crate::routine_tools::answering_run(app, caller).await? else {
        bail!("You are not answering a routine's run here; routine_finish is for a routine to end itself.");
    };
    let id: String = sqlx::query_scalar("SELECT routine FROM routine_runs WHERE id = ?").bind(&run).fetch_one(&app.hub.read).await?;
    let Some((owner, routine)) = crate::routines::get(app, &id).await? else { bail!("The routine is gone.") };
    if !routine.enabled {
        return Ok("The routine is already off.".into());
    }
    let before = routine.clone();
    let change = protocol::EditRoutine { enabled: Some(false), ..Default::default() };
    let changed = crate::routines::edit(app, &owner, routine, &change).await.map_err(|e| anyhow::anyhow!("{e:?}"))?;
    crate::access_log::routine(app, None, &changed, Some(&before), false).await;
    // What it warned of is over with its work; switched on again, its next run sets its alerts anew.
    crate::routine_alerts::resolve_all(app, &changed.id).await?;
    let said = Text::with(Key::RoutineFinished, [("name", changed.name.clone()), ("reason", reason)]).render(app.locale_of(&owner));
    app.hub.add_system_message(&changed.chat, &said).await?;
    // A routine that ends itself stops watching: the person hears of it even with the chat closed.
    crate::push::needs_you(app, &owner, Some((protocol::NoticeKind::Routine, &changed.bot)), &changed.name, &said).await;
    Ok("The routine is switched off and the person was told why. Finish this run's answer as usual.".into())
}
