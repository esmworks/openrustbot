//! A bot's tabs open in its own lasting context (`bot_profiles`). CEF makes that context's profile in the background,
//! and a tab created before it is ready is refused, so a bot's first tab waits here and opens once the context is up.

use crate::context::Lasting;
use crate::wire::{ContextKind, HostMsg};

impl super::EngineManager {
    /// Returns the message to handle now, or keeps a bot's tab until its context is ready.
    pub(super) fn hold_for_bot_context(&mut self, msg: HostMsg) -> Option<HostMsg> {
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

    /// Opens the held tabs whose context is ready now.
    pub(crate) fn release_bot_opens(&mut self) {
        if self.held_bot_opens.is_empty() {
            return;
        }
        for msg in std::mem::take(&mut self.held_bot_opens) {
            if let Some(ready) = self.hold_for_bot_context(msg) {
                self.handle(ready);
            }
        }
    }
}
