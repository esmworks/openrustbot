//! A bot's web addresses, on its page: what calls each, whether it is signed, what came of its last calls, and the form
//! that makes one. The address and the secret come once, when they are made, and stay on the page until the person says
//! they have them.

use crate::panels::Loaded;
use crate::routine_settings::small_button;
use crate::settings::{card, empty, item, note_rows};
use crate::text::t;
use crate::ui::{Ask, YesFor};
use crate::{Host, Incoming, shell};
use protocol::{BotWebhook, EditBotWebhook, MadeBotWebhook, NewBotWebhook, WebhookCall, WebhookOutcome};
use rune_kit::{Select, SelectAppearance, SelectOption};
use rune::tok::type_;
use rune::{El, TextEdit, TextStyle, Tx, col, el, icon, row, spacer, text};
use session_view::dock::{Variant, button};
use session_view::palette::Pal;

const FIRST: usize = 6;
/// The job select's first line: a routine of the address's own.
const OWN: &str = "own";
/// Who makes the secret, by the select's ids.
const SERVER: &str = "server";
const SENDER: &str = "sender";
const UNSIGNED: &str = "unsigned";
const ROUTINE_KEY: &str = "webhook-routine";
const SIGN_KEY: &str = "webhook-sign";

#[derive(Default)]
pub struct Page {
    /// The bot the rest is of.
    pub(crate) bot: String,
    /// None until read, and on a server that has none.
    list: Option<Vec<BotWebhook>>,
    /// The line that is open, its calls and whether all are shown.
    opened: Option<String>,
    calls: Vec<WebhookCall>,
    calls_all: bool,
    form: Option<Form>,
    /// What was made just now, shown until put away.
    made: Option<MadeBotWebhook>,
    /// The open address being tried with an example call.
    pub(crate) trying: Option<crate::webhook_try::Trying>,
}

impl Page {
    pub(crate) fn is_open(&self, webhook: &str) -> bool {
        self.opened.as_deref() == Some(webhook)
    }
}

struct Form {
    /// The address being changed; none for a new one.
    id: Option<String>,
    label: TextEdit,
    prompt: TextEdit,
    filter: TextEdit,
    secret: TextEdit,
    /// The app whose events are shown.
    app: Option<&'static str>,
    routine: String,
    sign: String,
    select: Option<&'static str>,
}

impl Form {
    fn new(of: Option<&BotWebhook>) -> Self {
        Form {
            id: of.map(|w| w.id.clone()),
            label: TextEdit::new(of.map_or("", |w| &w.label)),
            prompt: TextEdit::new(""),
            filter: TextEdit::new(of.and_then(|w| w.filter.as_deref()).unwrap_or("")),
            secret: TextEdit::new("").secure(),
            app: None,
            routine: of.map_or(OWN.to_owned(), |w| w.routine.clone()),
            sign: SERVER.to_owned(),
            select: None,
        }
    }

    fn filled(&self) -> bool {
        let words = |e: &TextEdit| !e.text.trim().is_empty();
        words(&self.label) && (self.routine != OWN || words(&self.prompt)) && (self.sign != SENDER || words(&self.secret))
    }

    fn to_new(&self) -> NewBotWebhook {
        let own = self.routine == OWN;
        let some = |e: &TextEdit| Some(e.text.trim().to_owned()).filter(|t| !t.is_empty());
        NewBotWebhook {
            label: self.label.text.trim().to_owned(),
            routine: (!own).then(|| self.routine.clone()),
            prompt: some(&self.prompt).filter(|_| own),
            timezone: Some(crate::panels::local_zone()),
            secret: some(&self.secret).filter(|_| self.sign == SENDER),
            unsigned: self.sign == UNSIGNED,
            filter: some(&self.filter),
        }
    }

    fn to_edit(&self) -> EditBotWebhook {
        let new = self.to_new();
        EditBotWebhook { label: Some(new.label), routine: new.routine, filter: Some(new.filter.unwrap_or_default()), enabled: None, secret: new.secret }
    }
}

/// What the server answered, for the bot it was asked about.
pub(crate) enum Read {
    List(Vec<BotWebhook>),
    Calls(String, Vec<WebhookCall>),
    /// An address changed.
    One(BotWebhook),
    Made(MadeBotWebhook),
    /// A call to begin a try of the address with.
    Example(String, protocol::TryBotWebhook),
    /// What came of a try of the address, or why it was refused.
    Tried(String, Result<protocol::TriedBotWebhook, String>),
    /// How the rehearsal of a try went on.
    TriedTo(protocol::RoutineTrial),
}

fn outcome(o: WebhookOutcome) -> &'static str {
    match o {
        WebhookOutcome::Ran => t!("webhooks_ran"),
        WebhookOutcome::Waiting => t!("webhooks_waiting"),
        WebhookOutcome::Filtered => t!("webhooks_filtered"),
        WebhookOutcome::Repeated => t!("webhooks_repeated"),
        WebhookOutcome::Ping => t!("webhooks_ping"),
        WebhookOutcome::BadSignature => t!("webhooks_bad_signature"),
        WebhookOutcome::Refused => t!("webhooks_refused"),
        WebhookOutcome::Unknown => t!("webhooks_other"),
    }
}

/// How many the bot has, for its row on the page; none where the server has no such thing.
pub(crate) fn count(s: &Host, bot: &str) -> Option<usize> {
    s.webhooks.list.as_ref().filter(|_| s.webhooks.bot == bot).map(Vec::len)
}

fn form_mut(s: &mut Host) -> &mut Form {
    s.webhooks.form.get_or_insert_with(|| Form::new(None))
}

/// The bot's page of its addresses.
pub(crate) fn page(s: &Host, p: &Pal, bot: &str) -> Option<Vec<El>> {
    let w = &s.webhooks;
    let list = w.list.as_ref().filter(|_| w.bot == bot)?;
    let mut out = Vec::new();
    if let Some(made) = &w.made {
        out.push(shown_once(s, p, made));
    }
    if let Some(f) = w.form.as_ref().filter(|f| f.id.is_none()) {
        out.push(form(s, p, f));
    }
    let mut rows: Vec<El> = list.iter().map(|one| address(s, p, one)).collect();
    if rows.is_empty() {
        rows.push(empty(p, "webhooks-none", t!("webhooks_none")));
    }
    out.push(card(p, "webhooks", None, None, rows));
    if w.form.is_none() {
        out.push(
            row()
                .key("webhooks-add-row")
                .w_full()
                .child(button(p, "webhooks-add", t!("webhooks_add"), Variant::Neutral, None, true).on_press(|s: &mut Host| {
                    s.webhooks.made = None;
                    s.webhooks.form = Some(Form::new(None));
                }))
                .child(spacer()),
        );
    }
    Some(out)
}

/// A value to be taken elsewhere, with a button that copies it.
pub(crate) fn copy_line(p: &Pal, key: &str, label: &str, value: String) -> El {
    let copied = value.clone();
    let boxed = el().w_full().min_w(0.0).px(12.0).py(9.0).radius(12.0).fill(p.layer2).child(text(value).font(TextStyle::new(13.0, 400.0)).color(p.text).truncate().min_w(0.0).selectable(true));
    crate::botpage::labelled(p, key, label, None).child(
        row()
            .key(format!("{key}-row"))
            .w_full()
            .gap(8.0)
            .center_y()
            .child(boxed.key(format!("{key}-box")).grow(1.0).shrink())
            .child(small_button(p, &format!("{key}-copy"), t!("routine_settings_copy"), &shell::COPY, true).on_press(move |_: &mut Host, tx: &mut Tx| tx.copy(copied.clone()))),
    )
}

/// The address and the secret just made, which no later page can show.
fn shown_once(s: &Host, p: &Pal, made: &MadeBotWebhook) -> El {
    let base = s.api.endpoint().base;
    let mut lines = vec![];
    if let Some(path) = &made.path {
        lines.push((t!("webhooks_address"), "webhook-made-url", format!("{base}{path}")));
    }
    if let Some(secret) = &made.secret {
        lines.push((t!("webhooks_secret"), "webhook-made-secret", secret.clone()));
    }
    let mut out = col()
        .key("webhook-made")
        .w_full()
        .padding(16.0)
        .gap(12.0)
        .radius(16.0)
        .border(1.0, p.border)
        .fill(p.layer1)
        .child(text(t!("webhooks_made", name = made.webhook.label)).font(TextStyle::new(14.0, 600.0)).color(p.text).wrap())
        .child(text(t!("webhooks_once")).font(type_::LABEL).color(p.muted).wrap());
    for (label, key, value) in lines {
        out = out.child(copy_line(p, key, label, value));
    }
    let near = made.path.is_some() && crate::routine_settings::local_only(&base);
    out.children(near.then(|| text(t!("routine_hook_local_only")).key("webhook-local").font(type_::LABEL).color(p.warning).wrap()))
        .child(row().key("webhook-made-done").w_full().child(spacer()).child(button(p, "webhook-done", t!("webhooks_have_it"), Variant::Submit, None, true).on_press(|s: &mut Host| s.webhooks.made = None)))
}

fn rule(key: &str, p: &Pal) -> El {
    el().key(key.to_owned()).w_full().h(1.0).fill(p.border_muted)
}

/// What an address is, in a line: what it runs, whether it is signed and how its last call went.
fn summary(w: &BotWebhook, now: i64) -> String {
    let last = w.last_call.as_ref().map(|c| format!("{} {}", outcome(c.outcome), shell::day_label(c.at, now)));
    let words = [
        (!w.enabled).then(|| t!("webhooks_off").to_owned()),
        Some(w.routine_name.clone()).filter(|n| *n != w.label),
        (!w.signed).then(|| t!("webhooks_is_unsigned").to_owned()),
        Some(last.unwrap_or_else(|| t!("webhooks_no_calls").to_owned())),
    ];
    words.into_iter().flatten().collect::<Vec<_>>().join(" · ")
}

fn address(s: &Host, p: &Pal, w: &BotWebhook) -> El {
    let page = &s.webhooks;
    if let Some(f) = page.form.as_ref().filter(|f| f.id.as_deref() == Some(w.id.as_str())) {
        return form(s, p, f);
    }
    let open = page.is_open(&w.id);
    let turned = icon(&shell::CHEVRON_DOWN, 16.0).color(p.muted).rotate(if open { std::f32::consts::PI } else { 0.0 });
    let id = w.id.clone();
    let head = item(p, &format!("webhook-{}-head", w.id), None, w.label.clone(), Some(summary(w, s.now_ms)), vec![turned])
        .role("button")
        .label(w.label.clone())
        .hover(p.layer2)
        .on_press(move |s: &mut Host| s.open_webhook(&id));
    let mut out = col().key(format!("webhook-{}", w.id)).w_full().child(head);
    if !open {
        return out;
    }
    let (id, on) = (w.id.clone(), w.enabled);
    out = out.child(rule("webhook-rule-on", p)).child(
        crate::botpage::parts::switch_row(p, "webhook-enabled", t!("webhooks_enabled"), t!("webhooks_enabled_hint"), on)
            .on_press(move |s: &mut Host| s.edit_webhook(&id, EditBotWebhook { enabled: Some(!on), ..Default::default() })),
    );
    if !w.signed {
        out = out.child(rule("webhook-rule-unsigned", p)).child(el().key("webhook-unsigned").w_full().px(16.0).py(12.0).child(text(t!("webhooks_unsigned_hint")).font(type_::LABEL).color(p.warning).wrap()));
    }
    let shown = if page.calls_all { page.calls.len() } else { FIRST.min(page.calls.len()) };
    for (i, c) in page.calls.iter().take(shown).enumerate() {
        let hint = [c.event.clone(), Some(shell::day_label(c.at, s.now_ms))].into_iter().flatten().collect::<Vec<_>>().join(" · ");
        out = out.child(rule(&format!("webhook-rule-{i}"), p)).child(item(p, &format!("webhook-call-{i}"), None, outcome(c.outcome), Some(hint), vec![]));
    }
    if shown < page.calls.len() {
        out = out.child(rule("webhook-rule-all", p)).child(note_rows::more(p, "webhook-calls-all", t!("webhooks_all_calls", count = page.calls.len()), |s| s.webhooks.calls_all = true));
    }
    if let Some(t) = page.trying.as_ref().filter(|t| t.is_for(&w.id)) {
        out = out.child(rule("webhook-rule-try", p)).child(crate::webhook_try::part(p, t));
    }
    out.child(rule("webhook-rule-actions", p)).child(actions(p, w))
}

fn actions(p: &Pal, w: &BotWebhook) -> El {
    let ask = |id: &str, key: &str, label: &str, title: &'static str, words: String, then: fn(String) -> YesFor| {
        let (id, label) = (id.to_owned(), label.to_owned());
        button(p, key, &label.clone(), Variant::Ghost, None, true).on_press(move |s: &mut Host| {
            s.asking = Some(Ask::Yes { title: title.into(), words: words.clone(), yes: t!("webhooks_yes"), then: then(id.clone()) });
        })
    };
    let one = w.clone();
    let stops = || t!("webhooks_old_stops", name = w.label);
    row()
        .key("webhook-actions")
        .w_full()
        .px(16.0)
        .py(12.0)
        .gap(8.0)
        .flex_wrap()
        .child(crate::webhook_try::open_button(p, w))
        .child(button(p, "webhook-edit", t!("logins_edit"), Variant::Neutral, None, true).on_press(move |s: &mut Host| s.webhooks.form = Some(Form::new(Some(&one)))))
        .child(ask(&w.id, "webhook-renew", t!("webhooks_renew"), t!("webhooks_renew"), stops(), |id| YesFor::RenewBotWebhook(id, false)))
        .child(ask(&w.id, "webhook-renew-secret", t!("webhooks_renew_secret"), t!("webhooks_renew_secret"), stops(), |id| YesFor::RenewBotWebhook(id, true)))
        .child(ask(&w.id, "webhook-delete", t!("logins_remove"), t!("webhooks_delete_title"), t!("webhooks_delete_words", name = w.label), YesFor::DeleteBotWebhook))
}

/// A select of the form; one is open at a time.
fn choose(p: &Pal, f: &Form, key: &'static str, label: &str, current: &str, options: &[SelectOption], pick: fn(&mut Form, &str)) -> El {
    let select = Select::options(key, options)
        .label(label.to_owned())
        .current(Some(current))
        .appearance(SelectAppearance::Field)
        .width(320.0)
        .menu_width(360.0)
        .open(f.select == Some(key))
        .on_toggle(move |s: &mut Host| {
            let f = form_mut(s);
            f.select = if f.select == Some(key) { None } else { Some(key) };
        })
        .on_close(|s: &mut Host| form_mut(s).select = None)
        .on_choose(move |s: &mut Host, chosen: &str, _: &mut Tx| {
            let f = form_mut(s);
            f.select = None;
            pick(f, chosen);
        });
    let mut trigger = el();
    crate::ui::mount(p, |k, layer| trigger = select.build(k, layer));
    trigger
}

fn form(s: &Host, p: &Pal, f: &Form) -> El {
    use crate::botpage::{input, labelled};
    let new = f.id.is_none();
    let mut routines: Vec<SelectOption> = if new { vec![SelectOption::new(OWN, t!("webhooks_job_own"))] } else { vec![] };
    routines.extend(s.store.routines().iter().filter(|r| r.bot == s.webhooks.bot && !r.follows_work).map(|r| SelectOption::new(r.id.clone(), r.name.clone())));
    let mut out = col()
        .key("webhook-form")
        .w_full()
        .padding(16.0)
        .gap(16.0)
        .radius(16.0)
        .border(1.0, p.border)
        .fill(p.layer1)
        .child(labelled(p, "webhook-label", t!("webhooks_label"), None).child(input(p, "webhook-label", t!("webhooks_label"), t!("webhooks_label_example"), &f.label, false, |s| &mut form_mut(s).label)))
        .child(crate::routine_hook_apps::picker(p, &f.filter.text, f.app, |s| {
            let f = form_mut(s);
            (&mut f.filter, &mut f.app)
        }))
        .child(labelled(p, "webhook-job", t!("webhooks_job"), Some(t!("webhooks_job_hint"))).child(choose(p, f, ROUTINE_KEY, t!("webhooks_job"), &f.routine, &routines, |f, id| f.routine = id.to_owned())));
    if new && f.routine == OWN {
        out = out.child(labelled(p, "webhook-prompt", t!("webhooks_prompt"), None).child(input(p, "webhook-prompt", t!("webhooks_prompt"), t!("webhooks_prompt_example"), &f.prompt, true, |s| &mut form_mut(s).prompt)));
    }
    let signs = if new {
        vec![SelectOption::new(SERVER, t!("webhooks_sign_server")), SelectOption::new(SENDER, t!("webhooks_sign_sender")), SelectOption::new(UNSIGNED, t!("webhooks_sign_none"))]
    } else {
        vec![SelectOption::new(SERVER, t!("webhooks_sign_keep")), SelectOption::new(SENDER, t!("webhooks_sign_sender"))]
    };
    let mut sign = labelled(p, "webhook-signing", t!("webhooks_signing"), Some(t!("webhooks_signing_hint"))).child(choose(p, f, SIGN_KEY, t!("webhooks_signing"), &f.sign, &signs, |f, id| f.sign = id.to_owned()));
    if f.sign == SENDER {
        sign = sign.child(input(p, "webhook-secret", t!("webhooks_secret"), "whsec_…", &f.secret, false, |s| &mut form_mut(s).secret));
    }
    if f.sign == UNSIGNED {
        sign = sign.child(text(t!("webhooks_unsigned_hint")).key("webhook-form-unsigned").font(type_::LABEL).color(p.warning).wrap());
    }
    out.child(sign)
        .child(
            labelled(p, "webhook-filter", t!("routine_settings_hook_filter"), Some(t!("routine_settings_hook_filter_hint")))
                .child(input(p, "webhook-filter", t!("routine_settings_hook_filter"), "action=opened", &f.filter, true, |s| &mut form_mut(s).filter)),
        )
        .child(
            row()
                .key("webhook-form-buttons")
                .w_full()
                .gap(8.0)
                .child(spacer())
                .child(button(p, "webhook-cancel", t!("webhooks_cancel"), Variant::Ghost, None, true).on_press(|s: &mut Host| s.webhooks.form = None))
                .child(button(p, "webhook-save", if new { t!("webhooks_create") } else { t!("botpage_save") }, Variant::Submit, None, f.filled()).on_press(|s: &mut Host| s.save_webhook())),
        )
}

impl Host {
    pub(crate) fn webhook_job(&self, work: impl std::future::Future<Output = anyhow::Result<Read>> + Send + 'static) {
        let bot = self.webhooks.bot.clone();
        self.spawn(async move {
            Some(match work.await {
                Ok(read) => Incoming::BotWebhooks(bot, read),
                Err(e) => Incoming::Panel(Loaded::Failed(t!("ui_failed", error = format!("{e:#}")))),
            })
        });
    }

    /// The addresses of the bot whose page opens; a server from before them has no answer, and then no row shows. The
    /// owner alone gets one.
    pub(crate) fn load_webhooks(&mut self, bot: &str) {
        self.webhooks = Page { bot: bot.to_owned(), ..Default::default() };
        let (api, bot) = (self.api.clone(), bot.to_owned());
        self.spawn(async move { api.bot_webhooks(&bot).await.ok().map(|l| Incoming::BotWebhooks(bot, Read::List(l.webhooks))) });
    }

    pub(crate) fn webhooks_read(&mut self, bot: &str, read: Read) {
        let w = &mut self.webhooks;
        // An answer that comes after another bot's page opened is of no use there.
        if w.bot != bot {
            return;
        }
        let put = |list: &mut Option<Vec<BotWebhook>>, one: BotWebhook| {
            let list = list.get_or_insert_default();
            match list.iter_mut().find(|x| x.id == one.id) {
                Some(old) => *old = one,
                None => list.push(one),
            }
        };
        match read {
            Read::List(list) => w.list = Some(list),
            Read::Calls(id, calls) if w.opened.as_deref() == Some(id.as_str()) => w.calls = calls,
            Read::Calls(..) => {}
            Read::One(one) => {
                put(&mut w.list, one);
                w.form = None;
                if let Some(t) = &mut w.trying {
                    t.forget_result();
                }
            }
            Read::Made(made) => {
                put(&mut w.list, made.webhook.clone());
                w.form = None;
                w.made = Some(made);
            }
            read @ (Read::Example(..) | Read::Tried(..) | Read::TriedTo(_)) => self.webhook_try_read(read),
        }
    }

    fn open_webhook(&mut self, id: &str) {
        let w = &mut self.webhooks;
        let shut = w.opened.as_deref() == Some(id);
        w.opened = (!shut).then(|| id.to_owned());
        w.calls = vec![];
        w.calls_all = false;
        w.trying = None;
        if !shut {
            let (api, bot, id) = (self.api.clone(), self.webhooks.bot.clone(), id.to_owned());
            self.webhook_job(async move { Ok(Read::Calls(id.clone(), api.bot_webhook_calls(&bot, &id).await?.calls)) });
        }
    }

    fn edit_webhook(&self, id: &str, change: EditBotWebhook) {
        let (api, bot, id) = (self.api.clone(), self.webhooks.bot.clone(), id.to_owned());
        self.webhook_job(async move { Ok(Read::One(api.edit_bot_webhook(&bot, &id, &change).await?)) });
    }

    fn save_webhook(&self) {
        let Some(f) = self.webhooks.form.as_ref().filter(|f| f.filled()) else { return };
        if let Some(id) = &f.id {
            return self.edit_webhook(id, f.to_edit());
        }
        let (api, bot, new) = (self.api.clone(), self.webhooks.bot.clone(), f.to_new());
        self.webhook_job(async move { Ok(Read::Made(api.new_bot_webhook(&bot, &new).await?)) });
    }

    pub(crate) fn renew_bot_webhook(&self, id: String, secret: bool) {
        let (api, bot) = (self.api.clone(), self.webhooks.bot.clone());
        self.webhook_job(async move { Ok(Read::Made(api.renew_bot_webhook(&bot, &id, secret).await?)) });
    }

    pub(crate) fn delete_bot_webhook(&self, id: String) {
        let (api, bot) = (self.api.clone(), self.webhooks.bot.clone());
        self.webhook_job(async move { Ok(Read::List(api.delete_bot_webhook(&bot, &id).await?.webhooks)) });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_is_unsigned_only_when_that_was_chosen_and_a_pasted_secret_goes_only_with_its_choice() {
        let mut f = Form::new(None);
        f.label = TextEdit::new("GitHub");
        assert!(!f.filled(), "what the bot does is not said");
        f.prompt = TextEdit::new("Look at it.");
        f.secret = TextEdit::new("whsec_typed_then_left");
        assert!(f.filled());
        let new = f.to_new();
        assert!(!new.unsigned && new.secret.is_none() && new.routine.is_none() && new.filter.is_none());
        f.sign = UNSIGNED.into();
        assert!(f.to_new().unsigned && f.to_new().secret.is_none());
        f.sign = SENDER.into();
        f.routine = "r1".into();
        let new = f.to_new();
        assert_eq!((new.secret.as_deref(), new.routine.as_deref(), new.prompt), (Some("whsec_typed_then_left"), Some("r1"), None));
    }

    #[test]
    fn a_change_that_clears_the_filter_says_so_and_leaves_the_secret() {
        let w = BotWebhook { id: "w".into(), label: "GitHub".into(), routine: "r1".into(), filter: Some("action=opened".into()), ..Default::default() };
        let mut f = Form::new(Some(&w));
        f.filter = TextEdit::new("");
        let change = f.to_edit();
        assert_eq!((change.filter.as_deref(), change.secret, change.enabled), (Some(""), None, None));
    }
}
