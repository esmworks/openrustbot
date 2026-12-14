//! This Mac's screen for the person's own bots: on a bot's page, while the window is on this computer's server, a
//! switch lets that bot look at the screen and use the mouse and keyboard here. The choice is kept on this Mac alone
//! (`Prefs::screen_bots`), as it is this Mac's screen; the app offers the bots chosen to the server and takes each
//! step itself (`mac_control`). While a bot uses the screen, the strip at the top of the screen and the menu bar say
//! so, and stopping it there turns its switch off.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use base64::Engine;
use protocol::Bot;
use protocol::computer::{MacAsk, MacTell};
use rune::{El, Tx};
use session_view::palette::Pal;

use crate::servers::Open;
use crate::text::t;
use crate::{Host, Incoming};

const RETRY_FIRST: Duration = Duration::from_secs(2);
const RETRY_MOST: Duration = Duration::from_secs(60);

/// How long a bot is still shown using the screen once its turn has ended, in milliseconds.
const SHOWN_FOR: i64 = 20_000;

/// What the link tells the window.
pub enum Event {
    /// A bot takes a step on the screen.
    Step(String),
}

/// The offer while there is one to make, and the bots that used the screen lately with the time of their last step.
#[derive(Default)]
pub struct ThisMac {
    link: Option<Link>,
    acting: HashMap<String, i64>,
}

struct Link {
    base: String,
    offer: tokio::sync::watch::Sender<Vec<String>>,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for Link {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// Takes a step the server sent and answers it.
fn answer(ask: &MacAsk) -> MacTell {
    match crate::mac_control::take(&ask.bot, &ask.step) {
        Ok(shot) => MacTell::Done {
            id: ask.id,
            png: base64::engine::general_purpose::STANDARD.encode(shot.png),
            width: shot.width,
            height: shot.height,
        },
        Err(why) => MacTell::Failed { id: ask.id, why },
    }
}

impl Host {
    /// Whether the window is on the server this Mac runs, the only one a bot may use this screen from.
    fn on_this_mac(&self) -> bool {
        cfg!(target_os = "macos") && self.open == Open::Here && self.me.is_some()
    }

    /// The bots chosen on this Mac that are here and the person's own.
    fn screen_offer(&self) -> Vec<String> {
        if !self.on_this_mac() {
            return vec![];
        }
        let me = self.me.as_ref().map(|m| m.id.as_str());
        let mut bots: Vec<String> = self
            .store
            .bots()
            .iter()
            .filter(|b| self.prefs.screen_bots.contains(&b.id) && b.owner.as_deref() == me)
            .map(|b| b.id.clone())
            .collect();
        bots.sort();
        bots
    }

    /// Keeps the offer to this computer's server for the bots chosen, told anew on the same link when they change,
    /// and no link while there are none. A step under way of a bot no longer chosen stops at its next event.
    pub(crate) fn this_mac_sync(&mut self) {
        let bots = self.screen_offer();
        crate::mac_control::allow(&bots);
        let base = self.endpoint.base.clone();
        if bots.is_empty() {
            self.this_mac.link = None;
            return;
        }
        if let Some(link) = self.this_mac.link.as_ref().filter(|l| l.base == base) {
            link.offer.send_if_modified(|now| {
                let changed = *now != bots;
                *now = bots.clone();
                changed
            });
            return;
        }
        self.this_mac.link = self.this_mac_link(base, bots);
    }

    fn this_mac_link(&self, base: String, bots: Vec<String>) -> Option<Link> {
        let (Some(rt), Some(waker)) = (&self.runtime, self.waker.clone()) else { return None };
        let (offer, offered) = tokio::sync::watch::channel(bots);
        let (api, inbox) = (self.api.clone(), self.inbox.clone());
        let take: Arc<dyn Fn(&MacAsk) -> MacTell + Send + Sync> = Arc::new(answer);
        let task = rt.spawn(async move {
            let mut pause = RETRY_FIRST;
            loop {
                let opened = std::time::Instant::now();
                let (inbox, waker) = (inbox.clone(), waker.clone());
                let heard = move |ask: &MacAsk| {
                    inbox.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push_back(Incoming::ThisMac(Event::Step(ask.bot.clone())));
                    waker();
                };
                if let Err(e) = api.serve_this_mac(offered.clone(), take.clone(), heard).await {
                    eprintln!("the link that offers this Mac's screen closed: {e:#}");
                }
                pause = if opened.elapsed() > RETRY_MOST { RETRY_FIRST } else { (pause * 2).min(RETRY_MOST) };
                tokio::time::sleep(pause).await;
            }
        });
        Some(Link { base, offer, task })
    }

    pub(crate) fn this_mac_event(&mut self, event: Event) {
        match event {
            Event::Step(bot) => {
                self.this_mac.acting.insert(bot, self.now_ms);
                self.refresh_tray();
            }
        }
    }

    /// Forgets the bots that stopped using the screen: their turn ended, or a while went by since their last step
    /// with none running. Says whether that changed what is shown.
    pub(crate) fn this_mac_poll(&mut self, now: f64, tx: &mut Tx) -> bool {
        let at = self.now_ms;
        let before = self.this_mac.acting.len();
        let store = &self.store;
        let at_work = |bot: &str| store.chats().iter().any(|c| c.bot == bot && store.live(&c.id).is_some());
        for (bot, last) in &mut self.this_mac.acting {
            if at_work(bot) {
                *last = at;
            }
        }
        self.this_mac.acting.retain(|_, last| at - *last < SHOWN_FOR);
        if let Some(next) = self.this_mac.acting.values().map(|last| last + SHOWN_FOR).min() {
            tx.wake_at(now + (next - at).max(0) as f64 / 1000.0);
        }
        let changed = self.this_mac.acting.len() != before;
        if changed {
            self.refresh_tray();
        }
        changed
    }

    /// The bots using the screen now, by name.
    pub(crate) fn screen_users(&self) -> Vec<Bot> {
        let mut users: Vec<Bot> = self.store.bots().iter().filter(|b| self.this_mac.acting.contains_key(&b.id)).cloned().collect();
        users.sort_by(|a, b| a.name.cmp(&b.name));
        users
    }

    /// Lets the bot use this Mac's screen, or no longer.
    pub(crate) fn set_screen(&mut self, bot: &str, on: bool) {
        self.prefs.screen_bots.retain(|b| b != bot);
        if on {
            self.prefs.screen_bots.push(bot.to_owned());
        } else {
            self.this_mac.acting.remove(bot);
        }
        self.save_prefs();
        self.this_mac_sync();
        self.refresh_tray();
    }

    /// The person took the screen back from the bot: its switch goes off, and its next step is refused.
    pub(crate) fn stop_screen(&mut self, bot: &str) {
        let name = self.store.bots().iter().find(|b| b.id == bot).map(|b| b.name.clone()).unwrap_or_default();
        self.set_screen(bot, false);
        self.note_here(t!("this_mac_stopped", bot = name));
    }
}

/// The switch on a bot's page, while the window is on this Mac's server.
pub(crate) fn bot_switch(s: &Host, p: &Pal, bot: Option<&Bot>) -> Option<El> {
    let bot = bot?;
    if !s.on_this_mac() || bot.owner.as_deref() != s.me.as_ref().map(|m| m.id.as_str()) {
        return None;
    }
    let on = s.prefs.screen_bots.contains(&bot.id);
    let id = bot.id.clone();
    Some(
        crate::bot_form::switch_card(p, "this-mac", t!("this_mac_switch"), t!("this_mac_switch_hint"), None, on)
            .on_press(move |s: &mut Host| s.set_screen(&id, !on)),
    )
}
