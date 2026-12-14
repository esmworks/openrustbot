//! A bot's tabs open in its own lasting context (`bot_profiles`). CEF makes that context's profile in the background,
//! and a tab created before it is ready is refused, so a bot's first tab waits here and opens once the context is up.
//! What the app sends for a waiting tab waits behind it, in order, and closing the tab drops both.

use crate::context::Lasting;
use crate::wire::{ContextKind, HostMsg};

fn tab_of(msg: &HostMsg) -> Option<u64> {
    serde_json::to_value(msg).ok()?.get("tab_id")?.as_u64()
}

impl super::EngineManager {
    /// Returns the message to handle now, or keeps it while its tab waits for its bot's context.
    pub(super) fn hold_for_bot_context(&mut self, msg: HostMsg) -> Option<HostMsg> {
        if !self.held_bot_opens.is_empty()
            && let Some(tab) = tab_of(&msg)
            && self.held_bot_opens.iter().any(|held| tab_of(held) == Some(tab))
        {
            if matches!(msg, HostMsg::CloseTab { .. }) {
                self.held_bot_opens.retain(|held| tab_of(held) != Some(tab));
            } else {
                self.held_bot_opens.push(msg);
            }
            return None;
        }
        let HostMsg::OpenTab { context: ContextKind::RemoteServer { server_id, proxy: None }, .. } = &msg else {
            return Some(msg);
        };
        if self.contexts.remembers_proxy(server_id) || crate::bot_profiles::folder(server_id).is_none() {
            return Some(msg);
        }
        match self.contexts.lasting_state(server_id) {
            Lasting::Ready | Lasting::Failed => Some(msg),
            Lasting::Starting => {
                self.held_bot_opens.push(msg);
                None
            }
            Lasting::Missing => {
                if self.contexts.start_lasting(server_id).is_err() {
                    return Some(msg);
                }
                self.held_bot_opens.push(msg);
                None
            }
        }
    }

    /// Hands on the waiting messages whose bot context is ready now, keeping each tab's messages in order.
    pub(crate) fn release_bot_opens(&mut self) {
        if self.held_bot_opens.is_empty() {
            return;
        }
        let mut waiting = Vec::new();
        for msg in std::mem::take(&mut self.held_bot_opens) {
            let tab = tab_of(&msg);
            if tab.is_some() && waiting.iter().any(|w: &HostMsg| tab_of(w) == tab) {
                waiting.push(msg);
                continue;
            }
            let open = matches!(msg, HostMsg::OpenTab { .. });
            match open.then(|| self.hold_for_bot_context(msg.clone())).unwrap_or(Some(msg)) {
                Some(now) => {
                    self.handle(now);
                }
                None => waiting.extend(std::mem::take(&mut self.held_bot_opens)),
            }
        }
        self.held_bot_opens.extend(waiting);
    }
}
