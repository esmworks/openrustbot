//! This Mac's screen for the person's own bots, while the window is on this computer's server. A bot that needs the
//! screen asks on a card in its chat, this once, from now on, or not; the app offers the screen to the server
//! (`Prefs::this_mac`) and keeps the bots let use it from now on (`Prefs::screen_bots`), on this Mac alone, as it is
//! this Mac's screen, and takes each step itself (`mac_control`). The settings' "This Mac" section turns asking off,
//! shows the system's permissions and takes a bot's from-now-on back. While a bot uses the screen, the strip at the
//! top of the screen and the menu bar say so, and stopping it there takes its from-now-on back too.
//!
//! A server elsewhere is offered the screen only once the person turned it on for that server
//! (`Prefs::screen_servers`), and there the app asks them itself, for the work at hand alone (`screen_leave`).

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use base64::Engine;
use protocol::Bot;
use protocol::computer::{MacAsk, MacTell};
use rune::{El, Tx};
use session_view::dock::{Variant, button};
use session_view::palette::Pal;

use crate::servers::Open;
use crate::settings::{card, item};
use crate::text::t;
use crate::{Host, Incoming, shell};

const RETRY_FIRST: Duration = Duration::from_secs(2);
const RETRY_MOST: Duration = Duration::from_secs(60);

/// How long a bot is still shown using the screen once its turn has ended, in milliseconds.
const SHOWN_FOR: i64 = 20_000;

/// What the link tells the window.
pub enum Event {
    /// A bot takes a step on the screen.
    Step(String),
    /// The person let a bot use the screen from now on, on a card in its chat.
    Always(String),
    /// What the app asks the person about a bot changed (`screen_leave`).
    Asks,
}

/// The offer while there is one to make, the bots that used the screen lately with the time of their last step, and
/// the bots the person stopped, kept from the screen until their turn ends; and whether the person is at it.
#[derive(Default)]
pub struct ThisMac {
    link: Option<Link>,
    acting: HashMap<String, i64>,
    stopped: std::collections::HashSet<String>,
    pub(crate) at: crate::at_computer::AtThis,
    pub(crate) leaves: crate::screen_leave::Leaves,
}

struct Link {
    base: String,
    offer: tokio::sync::watch::Sender<MacTell>,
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
    pub(crate) fn on_this_mac(&self) -> bool {
        cfg!(target_os = "macos") && self.open == Open::Here && self.me.is_some()
    }

    /// The saved server elsewhere the window is on, by id, when this is a Mac.
    fn elsewhere(&self) -> Option<&str> {
        match &self.open {
            Open::Remote(id) if cfg!(target_os = "macos") && self.me.is_some() => Some(id),
            _ => None,
        }
    }

    /// Whether the bots of the server the window is on may come to use this screen.
    pub(crate) fn offers_screen(&self) -> bool {
        self.on_this_mac() || self.elsewhere().is_some_and(|id| self.prefs.screen_servers.iter().any(|s| s == id))
    }

    /// The person's own bots here.
    pub(crate) fn own_bots(&self) -> Vec<&Bot> {
        let me = self.me.as_ref().map(|m| m.id.as_str());
        self.store.bots().iter().filter(|b| b.owner.as_deref() == me && b.archived != Some(true)).collect()
    }

    /// What this Mac offers the server the window is on: on one elsewhere never a bot that need not ask.
    fn screen_offer(&self) -> MacTell {
        if !self.on_this_mac() {
            let on = self.offers_screen();
            return MacTell::Offer { bots: vec![], ask: on, here: on };
        }
        let mut always: Vec<String> = self.own_bots().into_iter().filter(|b| self.prefs.screen_bots.contains(&b.id)).map(|b| b.id.clone()).collect();
        always.sort();
        MacTell::Offer { bots: always, ask: self.prefs.this_mac, here: false }
    }

    /// Keeps the offer to this computer's server, told anew on the same link when it changes, and no link while there
    /// is nothing to offer. A step under way of a bot that may no longer use the screen stops before its next press.
    pub(crate) fn this_mac_sync(&mut self) {
        self.at_computer_sync();
        let offer = self.screen_offer();
        let (always, ask) = match &offer {
            MacTell::Offer { bots, ask, .. } => (bots.clone(), *ask),
            _ => return,
        };
        let nothing = always.is_empty() && !ask;
        let allowed: Vec<String> = if ask { self.own_bots().into_iter().map(|b| b.id.clone()).collect() } else { always };
        let allowed: Vec<String> = allowed.into_iter().filter(|b| !self.this_mac.stopped.contains(b)).collect();
        crate::mac_control::allow(&allowed);
        let base = self.endpoint.base.clone();
        if nothing {
            self.this_mac.link = None;
            self.this_mac.leaves.close(false);
            return;
        }
        if let Some(link) = self.this_mac.link.as_ref().filter(|l| l.base == base) {
            link.offer.send_if_modified(|now| {
                let changed = *now != offer;
                *now = offer.clone();
                changed
            });
            return;
        }
        self.this_mac.link = self.this_mac_link(base, offer);
    }

    fn this_mac_link(&self, base: String, offer: MacTell) -> Option<Link> {
        let (Some(rt), Some(waker)) = (&self.runtime, self.waker.clone()) else { return None };
        let (offer, offered) = tokio::sync::watch::channel(offer);
        let (api, inbox) = (self.api.clone(), self.inbox.clone());
        let tell = Arc::new(move |event: Event| {
            inbox.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push_back(Incoming::ThisMac(event));
            waker();
        });
        let take: Arc<dyn Fn(&MacAsk) -> MacTell + Send + Sync> = if self.on_this_mac() {
            Arc::new(answer)
        } else {
            let (leaves, tell) = (self.this_mac.leaves.asker(), tell.clone());
            Arc::new(move |ask| {
                // A bot not offered, or stopped by the person, is refused without a question.
                let may = if crate::mac_control::allowed(&ask.bot) { leaves.wait(&ask.bot, &ask.step, || tell(Event::Asks)) } else { Ok(()) };
                may.map_or_else(|why| MacTell::Failed { id: ask.id, why }, |()| answer(ask))
            })
        };
        let task = rt.spawn(async move {
            let mut pause = RETRY_FIRST;
            loop {
                let opened = std::time::Instant::now();
                let heard = |ask: &MacAsk| tell(Event::Step(ask.bot.clone()));
                let kept = |bot: &str| tell(Event::Always(bot.to_owned()));
                if let Err(e) = api.serve_this_mac(offered.clone(), take.clone(), heard, kept).await {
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
            // Elsewhere a step first waits for the person's yes, which shows the bot as using the screen.
            Event::Step(bot) if self.on_this_mac() || self.this_mac.leaves.given(&bot) => self.screen_used(&bot),
            Event::Step(_) => {}
            Event::Asks => self.screen_asks(),
            Event::Always(bot) => {
                if !self.prefs.screen_bots.contains(&bot) {
                    self.prefs.screen_bots.push(bot);
                    self.save_prefs();
                }
                self.this_mac_sync();
            }
        }
    }

    pub(crate) fn screen_used(&mut self, bot: &str) {
        self.this_mac.acting.insert(bot.to_owned(), self.now_ms);
        self.refresh_tray();
    }

    /// A box waits for the person, who may be in another app.
    fn screen_asks(&self) {
        let Some(id) = self.this_mac.leaves.asking().filter(|_| !self.window_focused) else { return };
        let Some(bot) = self.own_bots().into_iter().find(|b| b.id == id) else { return };
        let chat = self.store.chats().iter().find(|c| c.bot == id && self.store.live(&c.id).is_some()).map(|c| c.id.clone()).unwrap_or_default();
        crate::os_notice::post(&format!("screen-{id}"), &t!("screen_leave_title", bot = bot.name), t!("screen_leave_notice"), &chat);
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
        let stopped = self.this_mac.stopped.len();
        self.this_mac.stopped.retain(|bot| at_work(bot));
        if self.this_mac.stopped.len() != stopped {
            self.this_mac_sync();
        }
        let leaves = &self.this_mac.leaves;
        self.this_mac.acting.retain(|bot, last| {
            let still = at - *last < SHOWN_FOR;
            // A yes given here is for the work it was asked for.
            if !still {
                leaves.take_back(bot);
            }
            still
        });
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

    /// Lets the bots ask to use this Mac's screen, or not.
    fn set_this_mac(&mut self, on: bool) {
        self.prefs.this_mac = on;
        // On a server elsewhere this is not what its bots go by: they stay shown, and their yes ends with their work.
        if !on && self.on_this_mac() {
            self.this_mac.acting.clear();
        }
        self.save_prefs();
        self.this_mac_sync();
        self.refresh_tray();
    }

    /// Lets the bots of the server elsewhere the window is on ask to use this Mac's screen, or not.
    fn set_screen_server(&mut self, on: bool) {
        let Some(id) = self.elsewhere().map(str::to_owned) else { return };
        self.prefs.screen_servers.retain(|s| *s != id);
        if on {
            self.prefs.screen_servers.push(id);
        } else {
            self.this_mac.acting.clear();
        }
        self.save_prefs();
        self.this_mac_sync();
        self.refresh_tray();
    }

    /// The bot asks again before it uses the screen.
    fn forget_always(&mut self, bot: &str) {
        self.prefs.screen_bots.retain(|b| b != bot);
        self.save_prefs();
        self.this_mac_sync();
    }

    /// The person took the screen back from the bot: the step under way stops before its next press, and the bot asks
    /// again next time.
    pub(crate) fn stop_screen(&mut self, bot: &str) {
        let name = self.store.bots().iter().find(|b| b.id == bot).map(|b| b.name.clone()).unwrap_or_default();
        self.this_mac.acting.remove(bot);
        self.this_mac.leaves.take_back(bot);
        self.this_mac.stopped.insert(bot.to_owned());
        self.prefs.screen_bots.retain(|b| b != bot);
        self.save_prefs();
        self.this_mac_sync();
        self.refresh_tray();
        self.note_here(t!("this_mac_stopped", bot = name));
    }
}

/// The settings' "This Mac" section: whether bots may ask, the system's permissions, and the bots that need not ask.
pub(crate) fn settings(s: &Host, p: &Pal) -> Vec<El> {
    let on = s.prefs.this_mac;
    let hint = if s.on_this_mac() { t!("this_mac_ask_hint").to_owned() } else { format!("{} {}", t!("this_mac_ask_hint"), t!("this_mac_elsewhere")) };
    let asking = card(p, "this-mac", Some(t!("this_mac_title")), None, vec![item(p, "this-mac-ask", None, t!("this_mac_ask"), Some(hint), vec![
        shell::switch(p, "this-mac-ask-switch", on).on_press(move |s: &mut Host| s.set_this_mac(!on)),
    ])]);
    let there = s.elsewhere().map(|_| {
        let on = s.offers_screen();
        card(p, "this-mac-there", Some(t!("this_mac_there_title", server = s.server_name(&s.open)).as_str()), None, vec![item(p, "this-mac-there-ask", None, t!("this_mac_there"), Some(t!("this_mac_there_hint").to_owned()), vec![
            shell::switch(p, "this-mac-there-switch", on).on_press(move |s: &mut Host| s.set_screen_server(!on)),
        ])])
    });
    let permission = |key: &str, label: &str, given: bool, pane: &'static str| {
        let state = if given { t!("this_mac_permission_given") } else { t!("this_mac_permission_missing") };
        let open = button(p, &format!("{key}-open"), t!("this_mac_permission_open"), Variant::Neutral, None, true).on_press(move |_: &mut Host| {
            let _ = crate::system_open::open(pane);
        });
        item(p, key, None, label.to_owned(), Some(state.to_owned()), if given { vec![] } else { vec![open] })
    };
    let permissions = card(p, "this-mac-permissions", Some(t!("this_mac_permissions")), Some(t!("this_mac_permissions_hint").to_owned()), vec![
        permission("this-mac-capture", t!("this_mac_capture"), crate::screen_native::may_capture(), "x-apple.systempreferences:com.apple.preference.security?Privacy_ScreenCapture"),
        permission("this-mac-control", t!("this_mac_control"), crate::screen_native::may_read(false), "x-apple.systempreferences:com.apple.preference.security?Privacy_Accessibility"),
    ]);
    let always: Vec<El> = s
        .own_bots()
        .into_iter()
        .filter(|b| s.prefs.screen_bots.contains(&b.id))
        .map(|b| {
            let id = b.id.clone();
            item(p, &format!("this-mac-always-{}", b.id), None, b.name.clone(), None, vec![
                button(p, &format!("this-mac-forget-{}", b.id), t!("this_mac_forget"), Variant::Ghost, None, true).on_press(move |s: &mut Host| s.forget_always(&id)),
            ])
        })
        .collect();
    let none = always.is_empty().then(|| t!("this_mac_always_none").to_owned());
    let bots = card(p, "this-mac-always", Some(t!("this_mac_always")), none, always);
    there.into_iter().chain([asking, permissions, bots]).collect()
}
