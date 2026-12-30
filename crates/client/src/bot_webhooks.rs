//! The web addresses other services call: a bot's, and a routine's own.

use crate::Api;
use protocol::{BotWebhook, BotWebhooks, EditBotWebhook, MadeBotWebhook, NewBotWebhook, RenewBotWebhook, TriedBotWebhook, TryBotWebhook, WebhookCalls};

impl Api {
    pub async fn bot_webhooks(&self, bot: &str) -> anyhow::Result<BotWebhooks> {
        self.call(self.http.get(self.url(&format!("/api/bots/{bot}/webhooks")))).await
    }

    /// The answer holds the address, and the secret when the server made it; neither is given again.
    pub async fn new_bot_webhook(&self, bot: &str, new: &NewBotWebhook) -> anyhow::Result<MadeBotWebhook> {
        self.call(self.http.post(self.url(&format!("/api/bots/{bot}/webhooks"))).json(new)).await
    }

    pub async fn edit_bot_webhook(&self, bot: &str, id: &str, change: &EditBotWebhook) -> anyhow::Result<BotWebhook> {
        self.call(self.http.patch(self.url(&format!("/api/bots/{bot}/webhooks/{id}"))).json(change)).await
    }

    /// A new address, or with `secret` a new secret, in place of the one before.
    pub async fn renew_bot_webhook(&self, bot: &str, id: &str, secret: bool) -> anyhow::Result<MadeBotWebhook> {
        self.call(self.http.post(self.url(&format!("/api/bots/{bot}/webhooks/{id}/renew"))).json(&RenewBotWebhook { secret })).await
    }

    pub async fn delete_bot_webhook(&self, bot: &str, id: &str) -> anyhow::Result<BotWebhooks> {
        self.call(self.http.delete(self.url(&format!("/api/bots/{bot}/webhooks/{id}")))).await
    }

    pub async fn bot_webhook_calls(&self, bot: &str, id: &str) -> anyhow::Result<WebhookCalls> {
        self.call(self.http.get(self.url(&format!("/api/bots/{bot}/webhooks/{id}/calls")))).await
    }

    /// An example call the address's filter lets through, to begin a try with.
    pub async fn bot_webhook_example(&self, bot: &str, id: &str) -> anyhow::Result<TryBotWebhook> {
        self.call(self.http.get(self.url(&format!("/api/bots/{bot}/webhooks/{id}/try")))).await
    }

    /// What the address would do with a call, without doing it.
    pub async fn try_bot_webhook(&self, bot: &str, id: &str, call: &TryBotWebhook) -> anyhow::Result<TriedBotWebhook> {
        self.call(self.http.post(self.url(&format!("/api/bots/{bot}/webhooks/{id}/try"))).json(call)).await
    }

    /// Gives the routine a new address that starts a run from outside; the old one stops working.
    pub async fn new_routine_webhook(&self, routine: &str) -> anyhow::Result<protocol::Routine> {
        self.call(self.http.post(self.url(&format!("/api/routines/{routine}/webhook")))).await
    }

    pub async fn drop_routine_webhook(&self, routine: &str) -> anyhow::Result<protocol::Routine> {
        self.call(self.http.delete(self.url(&format!("/api/routines/{routine}/webhook")))).await
    }
}
