//! Settings > Providers, its subscriptions card: signs the server's agent CLIs in to the person's own Claude, ChatGPT,
//! Google and OpenCode subscriptions. The server may be elsewhere and have no browser, so the sign-in runs there and only its page comes
//! here: the person opens it (here or on another device), and either enters the code shown here on it (ChatGPT, OpenCode) or
//! pastes back the code it shows (Claude, Google). While a sign-in is under way the page reads it again every few
//! seconds, so it shows when the CLI is done. Only the server's owner and admins get the list.

use crate::panels::{self, Loaded, Screen, Tab};
use crate::settings::{card, empty, item};
use crate::text::t;
use crate::ui::{Ask, YesFor};
use crate::Host;
use protocol::subscription::{SignIn, SignInState, SignedAccount, Subscription};
use rune::tok::type_;
use rune::{El, TextEdit, TextStyle, Tx, col, el, row, spacer, text};
use session_view::dock::{Variant, button};
use session_view::palette::Pal;

/// How often a sign-in under way is read again.
const POLL_MS: u64 = 2000;
#[derive(Default)]
pub struct Subs {
    /// The list once read; none while it is read, or when the server refused it.
    pub list: Option<Vec<Subscription>>,
    /// The code being pasted for the sign-in under way.
    pub code: TextEdit,
    /// A read again is waiting.
    pub polling: bool,
    /// The subscription whose request is on its way, so a second press does not send it again.
    pub busy: Option<String>,
}

pub fn section(s: &Host, p: &Pal) -> Vec<El> {
    // Only the owner and the admins get the list; anyone else sees the providers without it.
    let Some(list) = &s.settings.subs.list else {
        return if s.manages() { vec![panels::faint(p, t!("settings_loading"))] } else { vec![] };
    };
    let rows: Vec<El> = list.iter().map(|x| subscription(s, p, x, false)).collect();
    let rows = if rows.is_empty() { vec![empty(p, "subs-none", if here(s) { t!("subs_none_here") } else { t!("subs_none") })] } else { rows };
    vec![card(p, "subs", Some(t!("settings_section_subscriptions")), Some(hint(s)), rows)]
}

/// Whether the window shows this computer's own server, which the texts then name as this computer: to a person with
/// one computer, "the server" reads as a machine somewhere else.
fn here(s: &Host) -> bool {
    s.open == crate::servers::Open::Here
}

/// The card's hint, naming where the sign-ins are kept.
fn hint(s: &Host) -> String {
    if here(s) { t!("subs_hint_here") } else { t!("subs_hint") }.to_owned()
}

/// The subscriptions card for a server's setup, whose rows lead to no page behind it.
pub(crate) fn setup_section(s: &Host, p: &Pal) -> Vec<El> {
    let Some(list) = &s.settings.subs.list else { return vec![] };
    let rows: Vec<El> = list.iter().map(|x| subscription(s, p, x, true)).collect();
    if rows.is_empty() {
        return vec![];
    }
    vec![card(p, "subs", Some(t!("settings_section_subscriptions")), Some(hint(s)), rows)]
}

/// The subscription `kind` as last read.
fn of<'a>(s: &'a Host, kind: &str) -> Option<&'a Subscription> {
    s.settings.subs.list.as_ref()?.iter().find(|x| x.id == kind)
}

/// What the subscription is called, by its engine's name until the list is read.
pub fn name_of(s: &Host, kind: &str) -> String {
    of(s, kind).map_or_else(|| protocol::agent_name(kind).unwrap_or(kind).to_owned(), |x| x.name.clone())
}

/// The subscription's row on its own page, where it is the server's sign-in among the accounts; none while the list is
/// read or when the server does not have it.
pub fn own_row(s: &Host, p: &Pal, kind: &str) -> Option<El> {
    Some(subscription(s, p, of(s, kind)?, true))
}

/// The sign-in of an added account; none for one that has a token instead, or while the list is read.
pub fn account_of<'a>(s: &'a Host, a: &protocol::AiAccount) -> Option<&'a SignedAccount> {
    of(s, &a.kind)?.accounts.iter().find(|x| x.id == a.id)
}

/// The buttons that sign an added account in and out, and end or close the sign-in under way.
pub fn account_controls(s: &Host, p: &Pal, a: &SignedAccount) -> Vec<El> {
    let busy = s.settings.subs.busy.as_deref() == Some(a.id.as_str());
    let id = a.id.clone();
    match &a.sign_in {
        Some(i) => {
            let label = if under_way(i) { t!("settings_cancel") } else { t!("subs_close") };
            vec![button(p, &format!("subs-cancel-{}", a.id), label, Variant::GhostMuted, None, true).on_press(move |s: &mut Host| s.cancel_sign_in(id.clone()))]
        }
        None if a.signed_in => vec![sign_out(p, &a.id, &a.label, true, busy)],
        None => vec![
            button(p, &format!("subs-start-{}", a.id), t!("subs_sign_in"), Variant::Neutral, None, !busy).on_press(move |s: &mut Host| s.start_sign_in(id.clone())),
        ],
    }
}

/// Under an added account's row while it signs in.
pub fn account_form(s: &Host, p: &Pal, a: &SignedAccount, service: &str) -> Option<El> {
    let busy = s.settings.subs.busy.as_deref() == Some(a.id.as_str());
    a.sign_in.as_ref().map(|i| sign_in_form(s, p, &a.id, service, i, busy))
}

fn under_way(i: &SignIn) -> bool {
    matches!(i.state, SignInState::Waiting | SignInState::Checking)
}

/// One subscription's row; `on_its_page` is the row on the page that manages its accounts.
fn subscription(s: &Host, p: &Pal, x: &Subscription, on_its_page: bool) -> El {
    let f = &s.settings.subs;
    let letter = x.name.chars().next().map(|c| c.to_uppercase().to_string()).unwrap_or_default();
    let mark = el()
        .key("mark")
        .w(36.0)
        .h(36.0)
        .radius(10.0)
        .fill(p.layer3)
        .center()
        .child(text(letter).font(TextStyle::new(15.0, 600.0)).color(p.text));
    let status = match (x.installed, x.signed_in) {
        (false, _) => match &x.install_error {
            Some(why) if here(s) => t!("subs_install_failed_here", cli = x.cli, error = why),
            Some(why) => t!("subs_install_failed", cli = x.cli, error = why),
            None if here(s) => t!("subs_not_installed_here", cli = x.cli),
            None => t!("subs_not_installed", cli = x.cli),
        },
        (true, true) => t!("subs_signed_in", cli = x.cli),
        (true, false) => t!("subs_signed_out", cli = x.cli),
    };
    let busy = f.busy.as_deref() == Some(x.id.as_str());
    let running = x.sign_in.as_ref().is_some_and(under_way);
    let mut controls = vec![];
    // A subscription's accounts live on a page of their own, for whoever may see them. Signed in, the row leads there and
    // can end the login, and another sign-in is offered on that page; signed out, it leads there too, quietly beside the
    // sign-in, since bots can run on an account added there without the server's sign-in.
    let manages = !on_its_page && s.settings.accounts.list.is_some();
    let manage = |variant| {
        let kind = x.id.clone();
        button(p, &format!("subs-manage-{}", x.id), t!("subs_manage"), variant, None, true).on_press(move |s: &mut Host| s.manage_accounts(kind.clone()))
    };
    // Without its CLI only a Claude token can be added; the others are signed in through it.
    if manages && !x.installed && x.id == crate::models::CLAUDE {
        controls.push(manage(Variant::Ghost));
    }
    if x.installed && x.sign_in.is_none() {
        if manages && x.signed_in {
            controls.push(manage(Variant::Neutral));
        } else {
            let id = x.id.clone();
            // Signed in, the button only offers another account, quietly, so a working login does not read as one
            // that asks to be renewed.
            let (label, variant) =
                if x.signed_in { (t!("subs_use_other"), Variant::Ghost) } else { (t!("subs_sign_in"), Variant::Neutral) };
            if manages {
                controls.push(manage(Variant::Ghost));
            }
            controls.push(
                button(p, &format!("subs-start-{}", x.id), label, variant, None, !busy)
                    .on_press(move |s: &mut Host| s.start_sign_in(id.clone())),
            );
        }
        // Signed in, the login can also be ended, after a word on what that stops.
        if x.signed_in {
            controls.push(sign_out(p, &x.id, &x.name, false, busy));
        }
    }
    if x.sign_in.is_some() {
        let id = x.id.clone();
        let label = if running { t!("settings_cancel") } else { t!("subs_close") };
        controls.push(
            button(p, &format!("subs-cancel-{}", x.id), label, Variant::GhostMuted, None, true)
                .on_press(move |s: &mut Host| s.cancel_sign_in(id.clone())),
        );
    }
    let head = item(p, &format!("subs-{}", x.id), Some(mark), x.name.clone(), Some(status), controls);
    match &x.sign_in {
        Some(sign_in) => col().key(format!("subs-open-{}", x.id)).w_full().child(head).child(sign_in_form(s, p, &x.id, &x.name, sign_in, busy)),
        None => head,
    }
}

/// The quiet button that ends the login `id`, once the person has said yes to what that stops.
fn sign_out(p: &Pal, id: &str, name: &str, added: bool, busy: bool) -> El {
    let (key, id, name) = (format!("subs-out-{id}"), id.to_owned(), name.to_owned());
    button(p, &key, t!("subs_sign_out"), Variant::GhostMuted, None, !busy).on_press(move |s: &mut Host| {
        s.asking = Some(Ask::Yes {
            title: t!("subs_sign_out_title", name = name).into(),
            words: if added {
                t!("accounts_sign_out_words", name = name)
            } else if here(s) { t!("subs_sign_out_words_here", name = name) } else { t!("subs_sign_out_words", name = name) },
            yes: t!("subs_sign_out"),
            then: YesFor::SignOutSubscription(id.clone()),
        });
    })
}

/// Under the login `id` to `service` while it signs in: the page to open, then the code to enter there or the field for the code
/// it gives, and where the sign-in is.
fn sign_in_form(s: &Host, p: &Pal, id: &str, service: &str, sign_in: &SignIn, busy: bool) -> El {
    let mut form = col().key("subs-form").w_full().px(16.0).pb(16.0).gap(10.0);
    match sign_in.state {
        SignInState::Done => return form.child(text(t!("subs_done", name = service)).color(p.text).wrap()),
        SignInState::Failed => {
            let why = sign_in.error.clone().unwrap_or_default();
            let id = id.to_owned();
            return form.child(text(t!("subs_failed", error = why)).color(p.text).wrap()).child(
                row().key("subs-again").w_full().child(spacer()).child(
                    button(p, "subs-retry", t!("subs_try_again"), Variant::Neutral, None, !busy)
                        .on_press(move |s: &mut Host| s.start_sign_in(id.clone())),
                ),
            );
        }
        SignInState::Checking => return form.child(panels::faint(p, t!("subs_checking"))),
        SignInState::Waiting | SignInState::Unknown => {}
    }
    let (open, copy) = (sign_in.url.clone(), sign_in.url.clone());
    let step = if sign_in.code.is_some() { t!("subs_step_open_code") } else { t!("subs_step_open_paste") };
    form = form.child(text(step).color(p.text).wrap()).child(
        row()
            .key("subs-page")
            .w_full()
            .gap(8.0)
            .child(button(p, "subs-open", t!("subs_open_page"), Variant::Submit, None, true).on_press(move |s: &mut Host| {
                if let Err(e) = crate::system_open::open_link(&open) {
                    s.said = Some(t!("subs_cannot_open", error = e));
                }
            }))
            .child(button(p, "subs-copy", t!("subs_copy_link"), Variant::Ghost, None, true).on_press(move |_: &mut Host, tx: &mut Tx| {
                tx.copy(copy.clone());
            })),
    );
    match &sign_in.code {
        Some(code) => form
            .child(text(t!("subs_enter_code")).font(type_::LABEL).color(p.muted))
            .child(
                el().key("subs-code")
                    .px(16.0)
                    .py(10.0)
                    .radius(10.0)
                    .fill(p.layer3)
                    .child(text(code.clone()).font(TextStyle::new(22.0, 600.0)).color(p.text)),
            )
            .child(panels::faint(p, t!("subs_waiting"))),
        None => {
            let id = id.to_owned();
            let can_send = !busy && !s.settings.subs.code.text.trim().is_empty();
            form.child(panels::field(p, "subs-paste", t!("subs_paste_label"), &s.settings.subs.code, false, |s| &mut s.settings.subs.code))
                .child(
                    row().key("subs-send-row").w_full().child(spacer()).child(
                        button(p, "subs-send", t!("subs_send"), Variant::Submit, None, can_send)
                            .on_press(move |s: &mut Host| s.send_sign_in_code(id.clone())),
                    ),
                )
        }
    }
}

impl Host {
    pub(crate) fn load_subscriptions(&self) {
        let api = self.api.clone();
        self.job(async move { Ok(Loaded::Subscriptions(api.subscriptions().await?)) });
    }

    /// Reads the list for the Providers page, where someone the server does not show it to sees the providers alone,
    /// without a word of failure.
    pub(crate) fn load_subscriptions_quietly(&self) {
        let (api, manages) = (self.api.clone(), self.manages());
        self.spawn(async move {
            match api.subscriptions().await {
                Ok(list) => Some(crate::Incoming::Panel(Loaded::Subscriptions(list))),
                Err(e) if manages => Some(crate::Incoming::Panel(Loaded::Said(t!("panels_failed", error = format!("{e:#}"))))),
                Err(_) => None,
            }
        });
    }

    pub(crate) fn subscriptions_loaded(&mut self, list: Vec<Subscription>) {
        let f = &mut self.settings.subs;
        f.busy = None;
        f.list = Some(list);
        self.poll_subscriptions();
    }

    /// A request that failed lets the buttons be pressed again; the failure shows as the page's line.
    pub(crate) fn subscription_failed(&mut self, why: String) {
        self.settings.subs.busy = None;
        self.said = Some(why);
    }

    fn on_subscriptions(&self) -> bool {
        (self.screen == Screen::Settings && self.settings.tab == Tab::Providers) || crate::setup::on_ai(self)
    }

    fn poll_subscriptions(&mut self) {
        // A CLI the server is still downloading is read again too, so its row opens once it is there.
        let running = self.settings.subs.list.iter().flatten().any(|x| {
            (!x.installed && x.install_error.is_none()) || x.sign_in.iter().chain(x.accounts.iter().flat_map(|a| &a.sign_in)).any(under_way)
        });
        if !running || self.settings.subs.polling || !self.on_subscriptions() {
            return;
        }
        self.settings.subs.polling = true;
        self.spawn(async move {
            tokio::time::sleep(std::time::Duration::from_millis(POLL_MS)).await;
            Some(crate::Incoming::Panel(Loaded::SubscriptionsPoll))
        });
    }

    pub(crate) fn subscriptions_poll(&mut self) {
        self.settings.subs.polling = false;
        if self.on_subscriptions() {
            self.load_subscriptions();
        }
    }

    fn subscription_job(&mut self, id: String, work: impl std::future::Future<Output = anyhow::Result<()>> + Send + 'static) {
        self.settings.subs.busy = Some(id);
        self.said = None;
        let api = self.api.clone();
        self.spawn(async move {
            let loaded = match work.await {
                Ok(()) => match api.subscriptions().await {
                    Ok(list) => Loaded::Subscriptions(list),
                    Err(e) => Loaded::SubscriptionFailed(format!("{e:#}")),
                },
                Err(e) => Loaded::SubscriptionFailed(format!("{e:#}")),
            };
            Some(crate::Incoming::Panel(loaded))
        });
    }

    pub(crate) fn start_sign_in(&mut self, id: String) {
        self.settings.subs.code = TextEdit::new("");
        let api = self.api.clone();
        let which = id.clone();
        self.subscription_job(id, async move { api.start_sign_in(&which).await.map(|_| ()) });
    }

    pub(crate) fn send_sign_in_code(&mut self, id: String) {
        let code = self.settings.subs.code.text.trim().to_owned();
        if code.is_empty() {
            return;
        }
        self.settings.subs.code = TextEdit::new("");
        let api = self.api.clone();
        let which = id.clone();
        self.subscription_job(id, async move { api.sign_in_code(&which, &code).await.map(|_| ()) });
    }

    pub(crate) fn sign_out_subscription(&mut self, id: String) {
        self.settings.subs.code = TextEdit::new("");
        let api = self.api.clone();
        let which = id.clone();
        self.subscription_job(id, async move { api.sign_out(&which).await.map(|_| ()) });
    }

    pub(crate) fn cancel_sign_in(&mut self, id: String) {
        self.settings.subs.code = TextEdit::new("");
        let api = self.api.clone();
        let which = id.clone();
        self.subscription_job(id, async move { api.cancel_sign_in(&which).await });
    }
}
