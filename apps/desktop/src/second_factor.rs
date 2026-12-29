//! Settings › Connection's security card: the authenticator app whose codes the server asks for where a new device gets
//! in, its recovery codes, and the change of the access key; with the window that asks for a code wherever the server
//! wants one.

use protocol::{RecoveryCodes, SecondFactor, SecondFactorOn, SecondFactorSetup};
use rune::tok::type_;
use rune::{El, TextEdit, TextStyle, Tx, col, el, row, spacer, text, text_input};
use rune_kit::Dialog;
use session_view::dock::{Variant, button};
use session_view::palette::Pal;

use crate::Host;
use crate::panels::{Loaded, faint};
use crate::settings::{card, item, tag};
use crate::text::t;
use crate::ui::Ask;

/// What a code is asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum For {
    /// Showing a pairing QR code.
    Pair,
    /// Turning the codes off.
    Off,
    NewRecovery,
    AccessKey,
}

/// The window, as it stands.
pub(crate) struct Window {
    what: What,
    code: TextEdit,
    /// What the server said to the last try.
    said: Option<String>,
    busy: bool,
}

enum What {
    /// The new secret, with its QR code.
    SetUp(SecondFactorSetup, usize, Vec<bool>),
    /// Asks before `For` is done, and for a code when the server wants one.
    Code(For, bool),
    /// Shown this once.
    Recovery(RecoveryCodes),
    AccessKey(String),
}

/// What came of asking the server.
pub(crate) enum News {
    State(SecondFactor),
    Begun(SecondFactorSetup),
    On(SecondFactorOn),
    Off,
    Recovery(RecoveryCodes),
    AccessKey(String),
    /// It was not done: a code is needed (`tried` none yet), or the server's words for the one given.
    Wants(For, Option<String>),
    /// The code for the setup was refused.
    NotOn(String),
}

impl News {
    pub(crate) fn wants(what: For, tried: bool, e: &anyhow::Error) -> News {
        News::Wants(what, tried.then(|| words(e)))
    }
}

/// The server's words, without the status the client adds for those who read a log.
fn words(e: &anyhow::Error) -> String {
    let all = format!("{e:#}");
    all.rsplit_once(" (").map_or(all.clone(), |(words, _)| words.to_owned())
}

impl Window {
    fn new(what: What) -> Self {
        Window { what, code: TextEdit::new(""), said: None, busy: false }
    }

    fn asks(&self) -> bool {
        matches!(self.what, What::SetUp(..) | What::Code(_, true))
    }
}

pub(crate) fn card_of(s: &Host, p: &Pal) -> El {
    let Some(f) = &s.settings.factor else {
        return card(p, "factor", Some(t!("factor_title")), None, vec![crate::settings::empty(p, "factor-wait", t!("settings_loading"))]);
    };
    let mut rows = vec![];
    if f.on {
        let off = button(p, "factor-off", t!("factor_turn_off"), Variant::GhostMuted, None, true).on_press(|s: &mut Host, tx: &mut Tx| s.ask_factor(For::Off, tx));
        rows.push(item(p, "factor-app", None, t!("factor_app"), Some(t!("factor_app_on_hint").into()), vec![tag(p, "factor-on", t!("factor_on")), off]));
        let renew = button(p, "factor-recovery-new", t!("factor_recovery_new"), Variant::Neutral, None, true).on_press(|s: &mut Host, tx: &mut Tx| s.ask_factor(For::NewRecovery, tx));
        rows.push(item(p, "factor-recovery", None, t!("factor_recovery"), Some(t!("factor_recovery_left", count = f.recovery_left)), vec![renew]));
    } else {
        let set = button(p, "factor-set-up", t!("factor_set_up"), Variant::Neutral, None, true).on_press(|s: &mut Host| s.begin_factor());
        rows.push(item(p, "factor-app", None, t!("factor_app"), Some(t!("factor_app_off_hint").into()), vec![set]));
    }
    if f.changes_access_key {
        let change = button(p, "factor-access-key", t!("factor_access_key_change"), Variant::Neutral, None, true).on_press(|s: &mut Host, tx: &mut Tx| s.ask_factor(For::AccessKey, tx));
        rows.push(item(p, "factor-key", None, t!("factor_access_key"), Some(t!("factor_access_key_hint").into()), vec![change]));
    }
    card(p, "factor", Some(t!("factor_title")), Some(t!("factor_hint").into()), rows)
}

pub(crate) fn dialog(p: &Pal, w: &Window) -> Dialog {
    let close = |s: &mut Host| s.close_factor();
    let mut body = col().key("factor-body").w_full().px(20.0).pb(20.0).gap(14.0);
    let (title, yes) = match &w.what {
        What::SetUp(setup, width, dark) => {
            body = body
                .child(faint(p, t!("factor_scan")))
                .child(row().key("factor-qr").w_full().child(spacer()).child(crate::pairing::qr(*width, dark)).child(spacer()))
                .child(faint(p, t!("factor_by_hand")))
                .child(copied(p, "factor-secret", &setup.secret));
            (t!("factor_set_up_title"), t!("factor_turn_on"))
        }
        What::Code(what, _) => {
            let (title, words, yes) = match what {
                For::Pair => (t!("factor_pair_title"), t!("factor_pair_words"), t!("factor_go_on")),
                For::Off => (t!("factor_off_title"), t!("factor_off_words"), t!("factor_turn_off")),
                For::NewRecovery => (t!("factor_new_recovery_title"), t!("factor_new_recovery_words"), t!("factor_recovery_new")),
                For::AccessKey => (t!("factor_key_title"), t!("factor_key_words"), t!("factor_access_key_change")),
            };
            body = body.child(text(words).color(p.muted).wrap());
            (title, yes)
        }
        What::Recovery(codes) => {
            let lines = codes.codes.iter().map(|c| text(c.clone()).font(TextStyle::new(13.0, 500.0).mono()).color(p.text).selectable(true));
            body = body
                .child(text(t!("factor_recovery_words")).color(p.muted).wrap())
                .child(col().key("factor-codes").w_full().padding(14.0).gap(6.0).radius(12.0).fill(p.layer2).children(lines));
            (t!("factor_recovery"), t!("factor_saved"))
        }
        What::AccessKey(key) => {
            body = body.child(text(t!("factor_key_made_words")).color(p.muted).wrap()).child(copied(p, "factor-key-made", key));
            (t!("factor_key_made_title"), t!("factor_saved"))
        }
    };
    if w.asks() {
        let input = text_input(&w.code, type_::BODY)
            .key("factor-code-input")
            .label(t!("factor_code_field").to_owned())
            .single_line()
            .color(p.text)
            .placeholder(t!("factor_code_field"), p.faint)
            .max_len(40)
            .on_edit(|s: &mut Host| match &mut s.asking {
                Some(Ask::Factor(w)) => &mut w.code,
                _ => &mut s.stray_edit,
            })
            .on_submit(|s: &mut Host, _| s.factor_yes())
            .grow(1.0);
        body = body.child(el().key("factor-code-box").w_full().px(12.0).py(9.0).radius(12.0).fill(p.layer1).border(1.0, p.border).child(input));
    }
    if let Some(said) = &w.said {
        body = body.child(text(said.clone()).color(p.danger).wrap());
    }
    let mut footer = row().key("factor-actions").w_full().gap(8.0);
    match &w.what {
        What::Recovery(codes) => {
            let all = codes.codes.join("\n");
            footer = footer.child(button(p, "factor-copy-all", t!("ask_keys_copy"), Variant::Ghost, None, true).on_press(move |_: &mut Host, tx: &mut Tx| tx.copy(all.clone()))).child(spacer());
        }
        What::AccessKey(_) => footer = footer.child(spacer()),
        _ => footer = footer.child(spacer()).child(button(p, "factor-cancel", t!("ui_cancel"), Variant::Ghost, None, true).on_press(close)),
    }
    let ready = !w.busy && (!w.asks() || !w.code.text.trim().is_empty());
    let footer = footer.child(button(p, "factor-yes", yes, Variant::Submit, None, ready).on_press(|s: &mut Host| s.factor_yes()));
    Dialog::new("factor-dialog", title).open(true).fit().width(420.0).close_button(false).on_close(close).child(body.child(footer))
}

/// A secret in a box, with the button that copies it.
fn copied(p: &Pal, key: &str, secret: &str) -> El {
    let all = secret.to_owned();
    row()
        .key(key.to_owned())
        .w_full()
        .px(12.0)
        .py(8.0)
        .gap(8.0)
        .center_y()
        .radius(12.0)
        .fill(p.layer2)
        .child(text(secret.to_owned()).font(TextStyle::new(12.0, 500.0).mono()).color(p.text).selectable(true).wrap_anywhere().grow(1.0).min_w(0.0))
        .child(button(p, &format!("{key}-copy"), t!("ask_keys_copy"), Variant::Ghost, None, true).on_press(move |_: &mut Host, tx: &mut Tx| tx.copy(all.clone())))
}

impl Host {
    /// Read quietly: a server too old for it has no such card.
    pub(crate) fn load_factor(&self) {
        let api = self.api.clone();
        self.spawn(async move { api.second_factor().await.ok().map(|f| crate::Incoming::Panel(Loaded::Factor(News::State(f)))) });
    }

    fn begin_factor(&self) {
        let api = self.api.clone();
        self.job(async move { Ok(Loaded::Factor(News::Begun(api.begin_second_factor().await?))) });
    }

    /// Opens the window before `what`: with the field for a code when one is asked of this app. The app of the server's
    /// own computer is asked none.
    fn ask_factor(&mut self, what: For, tx: &mut Tx) {
        let asks = self.settings.factor.as_ref().is_some_and(|f| f.on) && self.local_data.is_none();
        self.asking = Some(Ask::Factor(Box::new(Window::new(What::Code(what, asks)))));
        if asks {
            tx.focus("factor-code-input", false);
        }
    }

    fn factor_yes(&mut self) {
        let Some(Ask::Factor(w)) = &mut self.asking else { return };
        let code = w.code.text.trim().to_owned();
        if w.busy || (w.asks() && code.is_empty()) {
            return;
        }
        let given = w.asks().then(|| code.clone());
        let api = self.api.clone();
        let what = match &w.what {
            What::Recovery(_) | What::AccessKey(_) => return self.close_factor(),
            What::SetUp(..) => {
                w.busy = true;
                return self.job(async move {
                    Ok(Loaded::Factor(match api.confirm_second_factor(&code, &crate::servers::device_name()).await {
                        Ok(on) => News::On(on),
                        Err(e) => News::NotOn(words(&e)),
                    }))
                });
            }
            What::Code(what, _) => *what,
        };
        w.busy = true;
        if what == For::Pair {
            return self.pair_with(given);
        }
        self.job(async move {
            let tried = given.is_some();
            let done = match what {
                For::Off => api.end_second_factor(given).await.map(|()| News::Off),
                For::NewRecovery => api.new_recovery_codes(given).await.map(News::Recovery),
                For::AccessKey | For::Pair => api.change_access_key(given).await.map(|k| News::AccessKey(k.key)),
            };
            Ok(Loaded::Factor(done.unwrap_or_else(|e| News::wants(what, tried || !client::code_needed(&e), &e))))
        });
    }

    fn close_factor(&mut self) {
        self.asking = None;
        self.load_factor();
    }

    /// Closes the window once what it asked for is done.
    pub(crate) fn factor_done(&mut self) {
        if matches!(self.asking, Some(Ask::Factor(_))) {
            self.asking = None;
        }
    }

    pub(crate) fn factor_news(&mut self, news: News) {
        let mut show = |what| self.asking = Some(Ask::Factor(Box::new(Window::new(what))));
        match news {
            News::State(state) => self.settings.factor = Some(state),
            News::Begun(setup) => match crate::pairing::drawn(&setup.link) {
                Ok((width, dark)) => show(What::SetUp(setup, width, dark)),
                Err(e) => self.said = Some(t!("panels_qr_failed", error = e)),
            },
            News::On(on) => {
                show(What::Recovery(on.recovery));
                if let Some(session) = on.session {
                    self.new_server_key(session.token);
                }
                self.load_factor();
                self.load_sessions();
            }
            News::Off => {
                self.asking = None;
                self.load_factor();
                self.say(t!("factor_is_off"), None);
            }
            News::Recovery(codes) => show(What::Recovery(codes)),
            News::AccessKey(key) => {
                show(What::AccessKey(key.clone()));
                // A session's token has a dot, the access key none: an app that came with the key goes on with the new one.
                if !self.endpoint.key.contains('.') && self.local_data.is_none() {
                    self.new_server_key(key);
                }
            }
            News::Wants(what, said) => match &mut self.asking {
                Some(Ask::Factor(w)) if matches!(&w.what, What::Code(now, _) if *now == what) => {
                    w.what = What::Code(what, true);
                    w.busy = false;
                    w.said = said;
                }
                _ => {
                    let mut window = Window::new(What::Code(what, true));
                    window.said = said;
                    self.asking = Some(Ask::Factor(Box::new(window)));
                }
            },
            News::NotOn(why) => {
                if let Some(Ask::Factor(w)) = &mut self.asking {
                    w.busy = false;
                    w.said = Some(why);
                }
            }
        }
    }

    /// Uses `key` for the open server from now on and keeps it for the next start: the one before opens it no more.
    fn new_server_key(&mut self, key: String) {
        self.endpoint.key = key.clone();
        self.api.set_endpoint(self.endpoint.clone());
        let crate::servers::Open::Remote(id) = &self.open else { return };
        let Some(remote) = self.servers.remotes.iter_mut().find(|r| r.id == *id) else { return };
        remote.key = key;
        if let Err(e) = self.servers.save() {
            self.said = Some(t!("servers_added_unsaved", name = self.server_name(&self.open), error = e));
        }
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a_refusal_is_told_without_the_status() {
        let e = anyhow::anyhow!("The code is not right. (403 Forbidden)");
        assert_eq!(super::words(&e), "The code is not right.");
        assert_eq!(super::words(&anyhow::anyhow!("no route to host")), "no route to host");
    }
}
