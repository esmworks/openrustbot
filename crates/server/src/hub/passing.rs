//! That a chat's running turn sums the conversation up, told to the apps that show the chat: the bot writes nothing for
//! a minute or two then, and a person who is not told takes it for stuck and stops it, which starts it over. Never
//! saved, but told to an app that connects meanwhile, as the wait is long enough for one to be opened again in it. An
//! engine may not tell the end, so it is over as well once the bot goes on: the apps take it so from what comes, and the
//! hub drops its note at the same moments ([`Hub::text`], [`Hub::thought`], a new step in [`Hub::tool`]).

use super::{Hub, Live};
use engine::Event;
use protocol::ServerMsg;

impl Hub {
    /// Tells what the chat's running turn is at beside its parts, which passes and is not saved.
    pub async fn passing(&self, chat: &str, event: &Event) {
        match event {
            Event::Writing { id, path, lines, text } => self.writing(chat, id, path, *lines, text).await,
            Event::SummingUp(on) => self.summing_up(chat, *on).await,
            _ => {}
        }
    }

    /// Notes that the chat's running turn began to sum the conversation up, or is done with it, and tells the clients.
    async fn summing_up(&self, chat: &str, on: bool) {
        let mut inner = self.inner.lock().await;
        let Some(live) = inner.live.get_mut(chat).filter(|l| on || l.summing_up) else { return };
        live.summing_up = on;
        // Sent with the turns held, so an app that connects now is told once, by this or by its snapshot.
        self.announce(told(chat, live));
    }
}

pub(super) fn told(chat: &str, live: &Live) -> ServerMsg {
    ServerMsg::SummingUp { chat: chat.to_owned(), turn: live.turn.clone(), on: live.summing_up }
}

/// The running turn whole, for the apps to take in place of what they have of it. A snapshot tells nothing of a summing
/// up, and an app that takes one drops what it knew of it, so that is told again after it.
pub(super) fn whole(chat: &str, live: &Live) -> impl Iterator<Item = ServerMsg> + use<> {
    let snapshot = ServerMsg::TurnSnapshot { chat: chat.to_owned(), turn: live.turn.clone(), bot: live.bot.id.clone(), parts: live.parts.clone() };
    std::iter::once(snapshot).chain(live.summing_up.then(|| told(chat, live)))
}
