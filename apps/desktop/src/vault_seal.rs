//! Settings › Kasa's switch for encrypting the server's database file. The server applies it at its next start,
//! so the card says when the file is not yet as the switch says, and for this computer's server offers that start.

use crate::Host;
use crate::panels::Loaded;
use crate::shell;
use crate::text::t;
use crate::ui::{Ask, YesFor};
use crate::{Incoming, servers};
use session_view::dock::{Variant, button};
use rune::tok::type_;
use rune::{El, TextStyle, col, row, text};
use session_view::palette::Pal;

pub fn view(s: &Host, p: &Pal) -> Vec<El> {
    let Some(state) = s.settings.connect.seal else { return vec![] };
    let mut words = col()
        .key("words")
        .grow(1.0)
        .min_w(0.0)
        .gap(6.0)
        .child(text(t!("seal_title").to_owned()).font(TextStyle::new(14.0, 500.0)).color(p.text))
        .child(text(t!("seal_hint").to_owned()).font(type_::LABEL).color(p.muted).wrap());
    if state.on != state.encrypted {
        let when = if state.on { t!("seal_on_next") } else { t!("seal_off_next") };
        words = words.child(text(when.to_owned()).font(type_::LABEL).color(p.text).wrap());
        // Only this computer's server is the app's to start again; another one waits for whoever runs it.
        if s.local_data.is_some() {
            words = words.child(row().key("seal-restart-row").child(button(p, "seal-restart", t!("seal_restart"), Variant::Neutral, None, true).on_press(ask_restart)));
        }
    }
    let on = state.on;
    vec![
        row()
            .key("seal")
            .role("button")
            .label(t!("seal_title").to_owned())
            .w_full()
            .px(16.0)
            .py(12.0)
            .gap(16.0)
            .radius(16.0)
            .center_y()
            .fill(shell::soft(p))
            .child(words)
            .child(shell::switch(p, "seal-switch", on))
            .on_press(move |s: &mut Host| s.set_database_encryption(!on)),
    ]
}

/// Asks first: a start cuts off the bots at work, as an update's does.
fn ask_restart(s: &mut Host) {
    let busy = s.store.chats().iter().any(|c| s.store.live(&c.id).is_some());
    s.asking = Some(Ask::Yes {
        title: t!("seal_restart_title").into(),
        words: if busy { t!("seal_restart_busy") } else { t!("seal_restart_detail") }.into(),
        yes: t!("seal_restart"),
        then: YesFor::RestartForSeal,
    });
}

impl Host {
    /// Stops this computer's server and starts it again, which converts the file, then opens the new one.
    pub(crate) fn restart_for_seal(&mut self) {
        let Some(data) = self.local_data.clone() else { return };
        self.switching = true;
        self.spawn(async move {
            let _one_at_a_time = crate::RESTARTING.lock().await;
            let bin = client::local::server_bin();
            let started = match client::local::pid(&data) {
                Some(pid) => client::local::replace(&data, pid, &bin, &[]).await,
                None => client::local::join_or_start(&data, &bin, &[]).await,
            };
            Some(match started {
                Ok(local) => {
                    *crate::STARTED.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = local.stop_on_quit;
                    Incoming::Switch { endpoint: local.endpoint, open: servers::Open::Here, local_data: Some(data), state: None }
                }
                Err(e) => Incoming::Panel(Loaded::ServerRefused(t!("seal_restart_failed", error = format!("{e:#}")))),
            })
        });
    }

    pub(crate) fn load_database_encryption(&self) {
        let api = self.api.clone();
        self.job(async move { Ok(Loaded::DatabaseEncryption(api.database_encryption().await?)) });
    }

    fn set_database_encryption(&self, on: bool) {
        let api = self.api.clone();
        self.job(async move { Ok(Loaded::DatabaseEncryption(api.set_database_encryption(on).await?)) });
    }
}
