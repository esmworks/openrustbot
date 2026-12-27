//! The setup a server is given once, over the whole window: the AI its bots work with, the model of the person's main
//! bot, and the ready-made bots to start with. It comes up on a server the person runs (its owner or an admin): on
//! this computer's own when the app starts on a computer it has not run on, and on any of them when no AI is connected
//! to it yet, as on a server added later. The AI's sign-in runs on the server the bots run on, so it is asked for there
//! and not once for the app. A login the server found on this computer already shows as connected on its step.
//!
//! Finished or skipped, the server is noted in `desktop-set-up` beside the app's choices and the setup does not come
//! back to it. A headless check leaves it out unless `--setup` asks for it: alone, it is decided as for a person;
//! `--setup ai`, `--setup model` and `--setup bots` show it on that step whatever the server has.

use std::path::PathBuf;
use std::sync::LazyLock;

use protocol::{Bot, Starter, UpdateBot};
use rune::{El, ScrollSpec, TextStyle, col, el, row, spacer, text};
use session_view::dock::{Variant, button};
use session_view::palette::Pal;

use crate::panels::Loaded;
use crate::servers::Open;
use crate::text::t;
use crate::{Host, shell};

/// What `check_setup` reads of the server: its subscriptions, its providers and, where the person may see them, its
/// Claude accounts; or why they could not be read.
pub(crate) type SetupRead = Box<Result<(Vec<protocol::subscription::Subscription>, Vec<protocol::Provider>, Option<Vec<protocol::AiAccount>>), String>>;

/// The steps, in order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Step {
    #[default]
    Ai,
    Model,
    Bots,
}

const STEPS: [Step; 3] = [Step::Ai, Step::Model, Step::Bots];

/// How far this server's setup has got in this run of the app.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Phase {
    /// Nothing asked yet.
    #[default]
    Unknown,
    /// Whether an AI is connected is being read.
    Checking,
    Showing,
    /// Not wanted on this server, or done.
    Off,
}

#[derive(Default)]
pub struct Setup {
    phase: Phase,
    pub(crate) step: Step,
    /// The providers that take a key are listed under the subscriptions.
    keys_open: bool,
    /// The ready-made bots added here, by id.
    added: Vec<String>,
}

/// Whether the setup covers the window.
pub(crate) fn shown(s: &Host) -> bool {
    s.setup.phase == Phase::Showing
}

/// Whether the setup shows its AI step, where a sign-in under way is read again.
pub(crate) fn on_ai(s: &Host) -> bool {
    shown(s) && s.setup.step == Step::Ai
}

/// The app had saved no choices on this computer when it started.
static NEW_COMPUTER: LazyLock<bool> = LazyLock::new(|| !crate::prefs::file().exists());

/// Notes, before anything is saved, whether this is the app's first start on this computer.
pub(crate) fn note_start() {
    LazyLock::force(&NEW_COMPUTER);
}

fn asked_for() -> bool {
    std::env::args().any(|a| a == "--setup")
}

/// The step `--setup <step>` shows the setup on, whatever the server has.
fn forced_step() -> Option<Step> {
    let args: Vec<String> = std::env::args().collect();
    args.windows(2).find_map(|w| match w {
        [flag, step] if flag == "--setup" => step_named(step),
        _ => None,
    })
}

fn step_named(name: &str) -> Option<Step> {
    match name {
        "ai" => Some(Step::Ai),
        "model" => Some(Step::Model),
        "bots" => Some(Step::Bots),
        _ => None,
    }
}

/// Whether the setup is thought of at all on a server: one the person runs, whose setup is not over here.
fn wanted(runs_it: bool, done: &[String], key: &str) -> bool {
    runs_it && !done.iter().any(|d| d == key)
}

/// Once what answers on the server is known: whether the setup comes up.
fn comes_up(connected: bool, first_start: bool) -> bool {
    first_start || !connected
}

/// Whether the setup is still being decided, so the opening screen stays.
pub(crate) fn deciding(s: &Host) -> bool {
    s.setup.phase == Phase::Checking
}

/// For headless checks: the setup has read what its step shows.
pub(crate) fn ready(s: &Host) -> bool {
    match s.setup.phase {
        Phase::Checking => false,
        Phase::Showing => match s.setup.step {
            Step::Ai => s.settings.subs.list.is_some() && s.settings.providers.is_some(),
            Step::Model => s.settings.agents.is_some(),
            Step::Bots => s.discover.catalog.is_some(),
        },
        Phase::Unknown | Phase::Off => true,
    }
}

/// The file listing the servers whose setup is over, one key a line.
fn file() -> PathBuf {
    crate::prefs::file().with_file_name("desktop-set-up")
}

fn done_servers() -> Vec<String> {
    std::fs::read_to_string(file()).map(|s| parse_done(&s)).unwrap_or_default()
}

fn parse_done(text: &str) -> Vec<String> {
    text.lines().map(str::trim).filter(|l| !l.is_empty()).map(str::to_owned).collect()
}

/// The list with `key` added once, as it is written.
fn render_done(mut list: Vec<String>, key: String) -> String {
    if !list.contains(&key) {
        list.push(key);
    }
    list.join("\n") + "\n"
}

/// The open server's key in that list.
fn server_key(s: &Host) -> String {
    match &s.open {
        Open::Here => "here".into(),
        Open::Remote(id) => format!("remote:{id}"),
        Open::Given => format!("given:{}", s.endpoint.base),
    }
}

/// Whether some AI already answers on the server: a subscription signed in, a provider given a key, or a Claude
/// account added besides the server's own sign-in, which the list always holds whether it is signed in or not.
fn connected(s: &Host) -> bool {
    s.settings.subs.list.iter().flatten().any(|x| x.signed_in)
        || s.settings.providers.iter().flatten().any(|x| x.set)
        || s.settings.accounts.list.iter().flatten().any(|a| a.id != protocol::DEFAULT_ACCOUNT)
}

/// The bot the model step is about: the person's assistant, else their first pinned bot, else the one whose chat is open, else any of theirs.
fn main_bot(s: &Host) -> Option<Bot> {
    let own = crate::discover::own_bots(s);
    own.iter()
        .find(|b| b.assistant)
        .or_else(|| own.iter().find(|b| s.is_pinned(&b.id)))
        .or_else(|| s.open_bot_id().and_then(|id| own.iter().find(|b| b.id == id)))
        .or_else(|| own.first())
        .map(|b| (*b).clone())
}

/// The bot a new server makes its owner, named after Claude and put on it before the server knows which AI the person
/// has or which language they read.
const FIRST_BOT_NAME: &str = "Claude";
const FIRST_BOT_AVATAR: &str = "object:mascot-forest";

/// For the server's first bot while nobody has changed it: its name in the person's language and, when Claude is not
/// signed in, the first subscription that is. A bot the person named, moved or gave a model is left as it is. The
/// assistant has its name from the server already.
fn first_bot_change(bot: &Bot, signed_in: &[&str], name: &str) -> Option<UpdateBot> {
    let untouched = (bot.assistant || bot.name == FIRST_BOT_NAME)
        && bot.engine.as_deref().is_none_or(|e| e == "claude")
        && bot.model.as_deref().is_none_or(str::is_empty)
        && bot.avatar.as_deref() == Some(FIRST_BOT_AVATAR);
    if !untouched {
        return None;
    }
    let engine = if signed_in.contains(&"claude") { None } else { ["codex", "antigravity", "opencode"].into_iter().find(|e| signed_in.contains(e)) };
    let change = UpdateBot { name: (!bot.assistant).then(|| name.to_owned()), engine: engine.map(str::to_owned), ..Default::default() };
    (change != UpdateBot::default()).then_some(change)
}

impl Host {
    /// Once the server has said who the person is: someone who runs it and has not set it up here is asked whether
    /// an AI is connected.
    pub(crate) fn check_setup(&mut self) {
        if self.setup.phase != Phase::Unknown {
            return;
        }
        let wanted = if rune::is_headless() && !asked_for() {
            false
        } else {
            forced_step().is_some() || wanted(self.manages(), &done_servers(), &server_key(self))
        };
        if !wanted {
            self.setup.phase = Phase::Off;
            return;
        }
        self.setup.phase = Phase::Checking;
        // All three are read before the setup is decided, as any of them may say an AI answers; one that cannot be
        // read decides it as nothing to set up, so the opening screen does not wait on it.
        let api = self.api.clone();
        self.spawn(async move {
            let (subs, providers, accounts) = tokio::join!(api.subscriptions(), api.providers(), api.ai_accounts());
            let read = match (subs, providers) {
                // Someone the server does not let see the accounts has none to show; that is no failure.
                (Ok(subs), Ok(providers)) => Ok((subs, providers, accounts.ok())),
                (Err(e), _) | (_, Err(e)) => Err(format!("{e:#}")),
            };
            Some(crate::Incoming::Panel(Loaded::SetupRead(Box::new(read))))
        });
    }

    /// What answers on the server was read, or could not be: the setup comes up when none answers.
    pub(crate) fn setup_read(&mut self, read: SetupRead) {
        if self.setup.phase != Phase::Checking {
            return;
        }
        let forced = forced_step();
        match *read {
            Ok((subs, providers, accounts)) => {
                self.subscriptions_loaded(subs);
                self.settings.providers = Some(providers);
                if let Some(accounts) = accounts {
                    self.accounts_loaded(accounts);
                }
            }
            Err(why) if forced.is_none() => {
                eprintln!("the server's setup was not decided, as what answers there could not be read: {why}");
                self.setup.phase = Phase::Off;
                self.arrived();
                return;
            }
            Err(_) => {}
        }
        let first_start = *NEW_COMPUTER && self.open == Open::Here;
        if forced.is_none() && !comes_up(connected(self), first_start) {
            self.setup.phase = Phase::Off;
            self.arrived();
            return;
        }
        self.setup.phase = Phase::Showing;
        self.setup.step = forced.unwrap_or_default();
        self.ask_catalog();
        self.read_agents();
        self.arrived();
    }

    /// A ready-made bot added from the setup stays here rather than opening its chat.
    pub(crate) fn setup_added(&mut self, starter: Option<String>) -> bool {
        if !shown(self) {
            return false;
        }
        self.setup.added.extend(starter);
        true
    }

    fn setup_go(&mut self, step: Step) {
        self.said = None;
        self.model_menu = None;
        self.setup.step = step;
        match step {
            Step::Ai => self.load_subscriptions_quietly(),
            Step::Model => self.fit_first_bot(),
            Step::Bots => {}
        }
    }

    /// Once the AI is chosen: the server's first bot gets its name and that AI, so its model is asked for next, and
    /// that AI's models are read so its default is shown by the model it stands for.
    fn fit_first_bot(&mut self) {
        let Some(bot) = main_bot(self) else { return };
        let signed_in: Vec<&str> = self.settings.subs.list.iter().flatten().filter(|x| x.signed_in).map(|x| x.id.as_str()).collect();
        let change = first_bot_change(&bot, &signed_in, t!("setup_first_bot_name"));
        let engine = change.as_ref().and_then(|c| c.engine.clone()).or_else(|| bot.engine.clone());
        self.read_models(&crate::models::connection_of(&Bot { engine, ..bot.clone() }));
        let Some(change) = change else { return };
        let api = self.api.clone();
        self.act(async move { Ok(Loaded::Bot(api.update_bot(&bot.id, &change).await?)) });
    }

    /// Ends the setup for this server; finished, the main bot's chat opens.
    fn end_setup(&mut self, finished: bool) {
        self.setup.phase = Phase::Off;
        self.model_menu = None;
        self.said = None;
        let written = render_done(done_servers(), server_key(self));
        let file = file();
        let saved = file.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::write(&file, written));
        if let Err(e) = saved {
            self.say(t!("setup_not_saved", error = e.to_string()), None);
        }
        if finished && let Some(bot) = main_bot(self) {
            self.open_bot_chat(&bot.id);
        }
    }
}

/// The steps as thin bars with their names, the current one and those before it filled.
fn progress(p: &Pal, now: Step) -> El {
    let at = STEPS.iter().position(|s| *s == now).unwrap_or(0);
    let mut out = row().key("setup-progress").w_full().gap(8.0);
    for (i, step) in STEPS.iter().enumerate() {
        let name = match step {
            Step::Ai => t!("setup_step_ai"),
            Step::Model => t!("setup_step_model"),
            Step::Bots => t!("setup_step_bots"),
        };
        out = out.child(
            col()
                .key(format!("setup-progress-{i}"))
                .grow(1.0)
                .w(0.0)
                .gap(6.0)
                .child(el().key("bar").w_full().h(4.0).radius(2.0).fill(if i <= at { p.accent } else { p.border }))
                .child(text(name.to_owned()).font(TextStyle::new(12.0, if i == at { 600.0 } else { 400.0 })).color(if i == at { p.text } else { p.muted })),
        );
    }
    out
}

/// A few of the app's figures, standing side by side over the title.
fn figures(ids: &[&str], size: f32) -> El {
    let mut out = row().key("setup-figures").gap(size / 4.0).items_center();
    for id in ids {
        let figure = match crate::mascots::picture(id) {
            Some(px) => el().w(size).h(size).pixels(&px),
            None => el().w(size).h(size),
        };
        out = out.child(figure.key(format!("setup-figure-{id}")));
    }
    out
}

fn heading(p: &Pal, title: String, words: String) -> El {
    col()
        .key("setup-heading")
        .w_full()
        .gap(8.0)
        .items_center()
        .child(text(title).font(TextStyle::new(26.0, 700.0)).color(p.text).wrap().align(rune::Align::Center))
        .child(text(words).font(TextStyle::new(15.0, 400.0)).color(p.muted).wrap().align(rune::Align::Center))
}

/// A line under the heading: plain, or with a tick when what it says is done.
fn note(p: &Pal, key: &str, words: String, done: bool) -> El {
    row()
        .key(key.to_owned())
        .w_full()
        .gap(8.0)
        .px(14.0)
        .py(10.0)
        .radius(12.0)
        .center_y()
        .fill(if done { p.accent.alpha(0.12) } else { p.layer1 })
        .children(done.then(|| text("✓".to_owned()).font(TextStyle::new(14.0, 700.0)).color(p.accent)))
        .child(text(words).font(TextStyle::new(14.0, 400.0)).color(p.text).wrap_anywhere().grow(1.0).min_w(0.0))
}

fn ai_step(s: &Host, p: &Pal, server: &str) -> Vec<El> {
    let mut out = vec![
        figures(&["mascot-lilac", "mascot-planet", "mascot-headphones"], 64.0),
        heading(p, t!("setup_ai_title").into(), t!("setup_ai_words", server = server)),
    ];
    let names: Vec<String> = s
        .settings
        .subs
        .list
        .iter()
        .flatten()
        .filter(|x| x.signed_in)
        .map(|x| x.name.clone())
        .chain(s.settings.providers.iter().flatten().filter(|x| x.set).map(|x| x.name.clone()))
        .collect();
    let mut names = names;
    let claude_added = s.settings.accounts.list.iter().flatten().any(|a| a.id != protocol::DEFAULT_ACCOUNT);
    if claude_added && !names.iter().any(|n| n == "Claude") {
        names.insert(0, "Claude".to_owned());
    }
    out.push(if names.is_empty() {
        note(p, "setup-ai-state", t!("setup_ai_none").into(), false)
    } else {
        note(p, "setup-ai-state", t!("setup_ai_connected", names = names.join(", ")), true)
    });
    out.extend(crate::subscriptions::setup_section(s, p));
    let label = if s.setup.keys_open { t!("setup_ai_keys_hide") } else { t!("setup_ai_keys") };
    out.push(
        row()
            .key("setup-keys-row")
            .w_full()
            .child(button(p, "setup-keys", label, Variant::Ghost, None, true).on_press(|s: &mut Host| s.setup.keys_open = !s.setup.keys_open))
            .child(spacer()),
    );
    if s.setup.keys_open {
        out.extend(crate::settings::providers(s, p));
    }
    out
}

fn model_step(s: &Host, p: &Pal) -> Vec<El> {
    let Some(bot) = main_bot(s) else {
        return vec![
            figures(&["mascot-compass"], 72.0),
            heading(p, t!("setup_model_title_none").into(), if s.open == crate::servers::Open::Here { t!("setup_model_no_bot_here") } else { t!("setup_model_no_bot") }.into()),
        ];
    };
    let model = crate::models::label(s, &bot);
    let picked = bot.clone();
    let open = s.model_menu.is_some();
    let card = row()
        .key("setup-model-card")
        .w_full()
        .px(16.0)
        .py(14.0)
        .gap(14.0)
        .radius(16.0)
        .center_y()
        .fill(p.layer1)
        .border(1.0, p.border)
        .child(shell::avatar(&bot, 44.0))
        .child(
            col()
                .key("setup-model-words")
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(text(bot.name.clone()).font(TextStyle::new(15.0, 600.0)).color(p.text).truncate())
                .child(text(t!("setup_model_now", model = model)).font(TextStyle::new(13.0, 400.0)).color(p.muted).truncate()),
        )
        .child(
            // The model menu stands under the element keyed `model`, as it does under the chat header's button.
            button(p, "model", t!("setup_model_pick"), if open { Variant::Neutral } else { Variant::Submit }, None, true).on_press(move |s: &mut Host| {
                if s.model_menu.take().is_none() {
                    s.open_model_menu(&picked);
                }
            }),
        );
    let mut out = vec![
        el().key("setup-bot-face").child(shell::avatar(&bot, 88.0)),
        heading(p, t!("setup_model_title", bot = bot.name), t!("setup_model_words").into()),
        card,
    ];
    if !connected(s) {
        out.push(note(p, "setup-model-no-ai", t!("setup_model_no_ai").into(), false));
    }
    out
}

fn starter_row(s: &Host, p: &Pal, x: &Starter) -> El {
    let added = s.setup.added.contains(&x.id);
    let busy = s.discover.busy.as_deref() == Some(x.id.as_str());
    let control = if added {
        row()
            .key("setup-added")
            .gap(6.0)
            .center_y()
            .child(text("✓".to_owned()).font(TextStyle::new(14.0, 700.0)).color(p.accent))
            .child(text(t!("setup_bots_added").to_owned()).font(TextStyle::new(14.0, 500.0)).color(p.muted))
    } else {
        let id = x.id.clone();
        button(p, &format!("setup-add-{}", x.id), if busy { t!("setup_bots_adding") } else { t!("setup_bots_add") }, Variant::Neutral, None, s.discover.busy.is_none())
            .on_press(move |s: &mut Host| s.add_starter(&id))
    };
    let face = shell::avatar(&crate::discover::face_of(&x.id, x.avatar.as_deref(), x.color.as_deref()), 40.0);
    row()
        .key(format!("setup-starter-{}", x.id))
        .w_full()
        .px(16.0)
        .py(12.0)
        .gap(12.0)
        .center_y()
        .child(face)
        .child(
            col()
                .key("words")
                .grow(1.0)
                .min_w(0.0)
                .gap(2.0)
                .child(text(x.name.clone()).font(TextStyle::new(14.0, 600.0)).color(p.text))
                .child(text(x.description.clone()).font(TextStyle::new(13.0, 400.0)).color(p.muted).wrap()),
        )
        .child(control)
}

fn bots_step(s: &Host, p: &Pal) -> Vec<El> {
    let Some(c) = &s.discover.catalog else {
        return vec![heading(p, t!("setup_bots_title").into(), t!("setup_bots_words").into()), crate::panels::faint(p, t!("setup_loading"))];
    };
    let picks: Vec<&Starter> = c.featured.iter().filter_map(|id| c.starters.iter().find(|x| &x.id == id)).collect();
    let picks = if picks.is_empty() { c.starters.iter().take(6).collect() } else { picks };
    let faces: Vec<&str> = picks.iter().filter_map(|x| x.avatar.as_deref()?.strip_prefix("object:")).take(3).collect();
    let mut out = vec![];
    if !faces.is_empty() {
        out.push(figures(&faces, 64.0));
    }
    out.push(heading(p, t!("setup_bots_title").into(), t!("setup_bots_words").into()));
    let mut list = col().key("setup-starters").w_full().radius(16.0).fill(p.layer1).border(1.0, p.border);
    for (i, x) in picks.into_iter().enumerate() {
        if i > 0 {
            list = list.child(el().key(format!("rule-{i}")).w_full().h(1.0).fill(p.border_muted));
        }
        list = list.child(starter_row(s, p, x));
    }
    out.push(list);
    out
}

/// The row at the foot: skipping on the left, back and on to the right.
fn foot(p: &Pal, now: Step) -> El {
    let at = STEPS.iter().position(|s| *s == now).unwrap_or(0);
    let last = at + 1 == STEPS.len();
    let mut out = row()
        .key("setup-foot")
        .w_full()
        .gap(8.0)
        .center_y()
        .child(button(p, "setup-skip", t!("setup_skip"), Variant::GhostMuted, None, true).on_press(|s: &mut Host| s.end_setup(false)))
        .child(spacer());
    if let Some(before) = at.checked_sub(1).and_then(|i| STEPS.get(i)).copied() {
        out = out.child(button(p, "setup-back", t!("setup_back"), Variant::Ghost, None, true).on_press(move |s: &mut Host| s.setup_go(before)));
    }
    let next = STEPS.get(at + 1).copied();
    out.child(
        button(p, "setup-next", if last { t!("setup_finish") } else { t!("setup_next") }, Variant::Submit, None, true).on_press(move |s: &mut Host| match next {
            Some(step) => s.setup_go(step),
            None => s.end_setup(true),
        }),
    )
}

/// How wide the setup's column is, its header and foot with it.
const WIDTH: f32 = 600.0;

/// The setup over the whole window, under the row the window's own buttons sit in.
pub(crate) fn view(s: &Host, p: &Pal) -> El {
    let now = s.setup.step;
    let server = s.server_name(&s.open);
    let mut body = col().key("setup-body").w_full().max_w(WIDTH).px(24.0).pt(8.0).pb(40.0).gap(20.0).items_center();
    if let Some(said) = &s.said {
        body = body.child(note(p, "said", said.clone(), false));
    }
    let steps = match now {
        Step::Ai => ai_step(s, p, &server),
        Step::Model => model_step(s, p),
        Step::Bots => bots_step(s, p),
    };
    let top = col()
        .key("setup-top")
        .w_full()
        .pt(shell::TOP_ROW)
        .pb(16.0)
        .items_center()
        .child(
            col()
                .key("setup-top-inner")
                .w_full()
                .max_w(WIDTH)
                .px(24.0)
                .gap(14.0)
                .child(progress(p, now)),
        );
    let bottom = col()
        .key("setup-bottom")
        .w_full()
        .py(16.0)
        .items_center()
        .border_sides([1.0, 0.0, 0.0, 0.0], p.border)
        .child(col().key("setup-bottom-inner").w_full().max_w(WIDTH).px(24.0).child(foot(p, now)));
    col()
        .key("setup")
        .w_full()
        .h_full()
        .fill(p.bg_base)
        .child(top)
        .child(
            col()
                .key("setup-scroll")
                .w_full()
                .grow(1.0)
                .min_h(0.0)
                .scroll(ScrollSpec { stick_bottom: false })
                .child(col().key("setup-center").w_full().items_center().child(body.children(steps))),
        )
        .child(bottom)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_first_bot_is_named_for_the_person_and_put_on_the_ai_they_signed_in_to() {
        let first = Bot {
            name: FIRST_BOT_NAME.into(),
            engine: Some("claude".into()),
            avatar: Some(FIRST_BOT_AVATAR.into()),
            ..Default::default()
        };
        let kept = first_bot_change(&first, &["claude", "codex"], "Asistan").expect("untouched");
        assert_eq!((kept.name.as_deref(), kept.engine), (Some("Asistan"), None), "Claude signed in: it stays on Claude");
        let moved = first_bot_change(&first, &["codex", "antigravity"], "Asistan").expect("untouched");
        assert_eq!(moved.engine.as_deref(), Some("codex"));
        let google = first_bot_change(&first, &["antigravity"], "Asistan").expect("untouched");
        assert_eq!(google.engine.as_deref(), Some("antigravity"));
        let opencode = first_bot_change(&first, &["opencode"], "Asistan").expect("untouched");
        assert_eq!(opencode.engine.as_deref(), Some("opencode"));
        assert_eq!(first_bot_change(&first, &[], "Asistan").expect("untouched").engine, None, "nothing signed in: left on Claude");
        let named = Bot { name: "Ada".into(), ..first.clone() };
        assert!(first_bot_change(&named, &["codex"], "Asistan").is_none(), "a bot the person named");
        let modelled = Bot { model: Some("opus".into()), ..first.clone() };
        assert!(first_bot_change(&modelled, &["codex"], "Asistan").is_none(), "a bot given a model");
        let assistant = Bot { name: "Asistan".into(), assistant: true, ..first.clone() };
        assert!(first_bot_change(&assistant, &["claude"], "Asistan").is_none(), "named by the server, and Claude answers");
        let moved = first_bot_change(&assistant, &["codex"], "Asistan").expect("on an AI nobody signed in to");
        assert_eq!((moved.name, moved.engine.as_deref()), (None, Some("codex")));
        let elsewhere = Bot { engine: Some("codex".into()), ..first };
        assert!(first_bot_change(&elsewhere, &["claude"], "Asistan").is_none(), "a bot moved already");
    }

    #[test]
    fn a_server_is_thought_of_only_when_the_person_runs_it_and_has_not_set_it_up_here() {
        let done = vec!["here".to_owned()];
        assert!(wanted(true, &done, "remote:a"));
        assert!(!wanted(true, &done, "here"), "set up, or skipped, before");
        assert!(!wanted(false, &[], "remote:a"), "a member cannot connect the server's AI");
    }

    #[test]
    fn it_comes_up_where_nothing_answers_and_on_a_new_computer_whatever_does() {
        assert!(comes_up(false, false));
        assert!(!comes_up(true, false), "a server with an AI is left alone");
        assert!(comes_up(true, true), "a login found on a new computer shows as connected on the step");
    }

    #[test]
    fn the_list_of_servers_set_up_keeps_each_once() {
        let text = render_done(parse_done("here\n\n  remote:a \n"), "remote:a".into());
        assert_eq!(text, "here\nremote:a\n");
        assert_eq!(parse_done(&render_done(vec![], "given:http://x".into())), vec!["given:http://x".to_owned()]);
    }

    #[test]
    fn only_a_named_step_forces_it() {
        assert_eq!(step_named("model"), Some(Step::Model));
        assert_eq!(step_named("bots"), Some(Step::Bots));
        assert_eq!(step_named("ai"), Some(Step::Ai));
        assert_eq!(step_named("--snap"), None, "a bare --setup decides as for a person");
    }
}
