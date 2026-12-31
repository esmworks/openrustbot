//! This computer as the way out to the web for the person's bots' browsers. Some sites refuse a data centre's address
//! outright, a person's own click on their check included, and let the same browser in from a home connection. While
//! the setting is on, the app offers this computer to the server the window is on; the bots' browsers then reach the
//! sites through it. Only the web's own ports and public addresses are reached from here (`egress::public`): this
//! computer's own services and its home or office network stay out of the server's reach.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;

use session_view::palette::Pal;

use crate::settings::{card, item};
use crate::text::t;
use crate::{Host, Incoming, shell};
use rune::El;

const RETRY_FIRST: Duration = Duration::from_secs(2);
const RETRY_MOST: Duration = Duration::from_secs(60);

/// The offer while it is wanted, and what it did.
#[derive(Default)]
pub struct Exit {
    link: Option<Link>,
    /// Connections carried for the bots since the app started.
    carried: Arc<AtomicU64>,
    /// Whether the server holds the offer now.
    up: Arc<AtomicBool>,
}

/// The offer to one server, made again after a pause whenever the connection drops.
struct Link {
    base: String,
    task: tokio::task::JoinHandle<()>,
}

impl Drop for Link {
    fn drop(&mut self) {
        self.task.abort();
    }
}

impl Host {
    /// Keeps the offer open to the server the window is on while the setting is on, and closes it otherwise.
    pub(crate) fn exit_sync(&mut self) {
        // A guest's bots are someone else's, and the server refuses the offer.
        let wanted = self.prefs.route && self.me.is_some() && !self.is_guest();
        let base = self.endpoint.base.clone();
        if self.exit.link.as_ref().is_some_and(|l| wanted && l.base == base) {
            return;
        }
        if self.exit.link.take().is_some() {
            self.exit.up.store(false, Ordering::Release);
        }
        if wanted {
            self.exit.link = self.exit_link(base);
        }
    }

    fn exit_link(&self, base: String) -> Option<Link> {
        let (Some(rt), Some(waker)) = (&self.runtime, self.waker.clone()) else { return None };
        let (api, inbox) = (self.api.clone(), self.inbox.clone());
        let (carried, up) = (self.exit.carried.clone(), self.exit.up.clone());
        let tell = move || {
            inbox.lock().unwrap_or_else(std::sync::PoisonError::into_inner).push_back(Incoming::Exit);
            waker();
        };
        let task = rt.spawn(async move {
            let mut pause = RETRY_FIRST;
            loop {
                let counted = carried.clone();
                let dial: egress::Dial = Arc::new(move |host: String, port| {
                    let counted = counted.clone();
                    Box::pin(async move {
                        let dialed = egress::public::dial(&host, port).await.map_err(|(code, _)| code);
                        if dialed.is_ok() {
                            counted.fetch_add(1, Ordering::Relaxed);
                        }
                        dialed
                    })
                });
                let opened = std::time::Instant::now();
                let (now_up, told) = (up.clone(), tell.clone());
                let held = move || {
                    now_up.store(true, Ordering::Release);
                    told();
                };
                if let Err(e) = api.serve_egress(dial, held).await {
                    eprintln!("the way out through this computer closed: {e:#}");
                }
                up.store(false, Ordering::Release);
                tell();
                // A link that stayed up a while starts its pauses over; one refused at once (an older server) waits longer.
                pause = if opened.elapsed() > RETRY_MOST { RETRY_FIRST } else { (pause * 2).min(RETRY_MOST) };
                tokio::time::sleep(pause).await;
            }
        });
        Some(Link { base, task })
    }

    fn set_route(&mut self, on: bool) {
        self.prefs.route = on;
        self.save_prefs();
        self.exit_sync();
    }
}

/// The setting in Settings → Connection.
pub(crate) fn card_for(s: &Host, p: &Pal) -> El {
    let on = s.prefs.route;
    let carried = s.exit.carried.load(Ordering::Relaxed);
    let state = if !on {
        t!("exit_hint").to_owned()
    } else if s.exit.up.load(Ordering::Acquire) {
        format!("{} {}", t!("exit_hint"), t!("exit_carried", count = carried))
    } else {
        format!("{} {}", t!("exit_hint"), t!("exit_waiting"))
    };
    card(
        p,
        "exit",
        Some(t!("exit_title")),
        None,
        vec![item(p, "exit-route", None, t!("exit_route"), Some(state), vec![
            shell::switch(p, "exit-route-switch", on).on_press(move |s: &mut Host| s.set_route(!on)),
        ])],
    )
}
