//! The work the agents left running in the background, chat by chat, as the apps show it: a command or a sub-agent that
//! goes on after the turn that started it. Until it showed, a person could neither see that something still ran nor
//! end it, as Stop ends a turn and none runs. It is kept in memory alone and told like a computer's state, outside the
//! change log: it is true only while the agent's process lives, and a log read later would bring back work long gone.

use crate::App;
use protocol::{BackgroundWork, ServerMsg};
use std::collections::HashMap;
use std::sync::{Mutex, MutexGuard, PoisonError};

/// The most of a piece of work's description the apps are told.
const WHAT_MAX: usize = 160;

#[derive(Default)]
pub struct LeftRunning(Mutex<HashMap<String, Vec<BackgroundWork>>>);

impl LeftRunning {
    fn lock(&self) -> MutexGuard<'_, HashMap<String, Vec<BackgroundWork>>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Every chat with work left running, for an app that just connected.
    pub fn all(&self) -> Vec<(String, Vec<BackgroundWork>)> {
        self.lock().iter().map(|(chat, work)| (chat.clone(), work.clone())).collect()
    }

    /// Takes what runs in `chat` now and tells the apps when it changed.
    pub(crate) fn told(&self, app: &App, chat: &str, now: &[engine::BackgroundWork]) {
        // Asked at every event of a turn, so the usual answer (nothing, as before) costs no copy.
        let work: Vec<BackgroundWork> = now
            .iter()
            .map(|w| BackgroundWork { id: w.id.clone(), what: crate::hub::excerpt(&crate::canary::scrub(&w.what), WHAT_MAX), since: w.since })
            .collect();
        {
            let mut chats = self.lock();
            if chats.get(chat).map_or(&[][..], Vec::as_slice) == work.as_slice() {
                return;
            }
            if work.is_empty() {
                chats.remove(chat);
            } else {
                chats.insert(chat.to_owned(), work.clone());
            }
        }
        app.hub.announce(ServerMsg::Background { chat: chat.to_owned(), work });
    }
}
