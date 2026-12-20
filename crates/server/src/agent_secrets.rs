//! The secrets a chat's agent is given, so that what it fails with is shown without them. A provider may echo a key
//! back in its error, and a custom endpoint's key has no shape a rule would know; hidden by its value, it is hidden
//! whatever it looks like.

use crate::App;
use crate::hub::ChatRow;

/// The keys the chat's agent may run on: its process's key to the server's own tools, every added Claude account's
/// secret (a turn may have moved to a backup account, and the one it failed on may rest by now, so which one it was
/// is not asked) with those removed or replaced while an agent could still hold them, and the provider key of a
/// Codezal bot. (Connections never reach the agent: their tokens stay with the server, which calls them for it.)
pub async fn given(app: &App, chat: &ChatRow) -> Vec<String> {
    let mut out = app.mcp_keys.of_chat(&chat.id);
    // Where the commands a bot runs could read them, added accounts are not used, so no agent holds one.
    if chat.engine == "claude" && crate::ai_accounts::secrets_hidden(app) {
        for account in crate::ai_accounts::list(app).await.unwrap_or_default() {
            if let Some((_, credential)) = crate::ai_accounts::credential(app, &account.id).await {
                out.push(credential.secret);
            }
        }
        out.extend(crate::ai_accounts::retired());
    }
    if chat.engine == "codezal" {
        // A routine's or a step's model, and the row's own: a fallback run's row keeps the chat but names its model.
        let mut models: Vec<String> = crate::routine_model::model_of_chat(app, &chat.id).await.into_iter().collect();
        if let Some(own) = chat.bot.model.clone().filter(|m| !models.contains(m)) {
            models.push(own);
        }
        for model in models {
            if let Ok(provider) = crate::runner::codezal_provider(app, chat, &model).await {
                out.push(provider.api_key);
            }
        }
    }
    out
}

/// What a failed turn says, without the chat's own secrets and without what looks like any other.
pub async fn hidden_in(app: &App, chat: &ChatRow, why: &str) -> String {
    engine::output::without_secrets(&engine::output::without_values(why, &given(app, chat).await))
}
