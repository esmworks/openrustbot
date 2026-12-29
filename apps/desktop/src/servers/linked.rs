//! One bot on several of the person's servers. Each server has a bot of its own and only knows that it has a link; this
//! app, which is signed in to all of them, keeps which server has which link and so can say where else a bot is and go
//! there. The window is on one server at a time, so bringing a bot to another one happens in two halves: the link and
//! the bot's description are read here and carried along on the move, and taken there after the person looked at what
//! changes.
//!
//! What each server has is read again whenever the window is on it and kept beside the list of servers, without a word
//! of a bot but its name. A server taken off the list takes what was kept of it along.

use std::collections::BTreeMap;
use std::path::PathBuf;

use protocol::{Bot, BotChange, BotChanges, BotPart, CreateBot, Created, ExportedTemplate, LinkedBot, MatchBot, Schedule, ServerMsg};
use rune::{El, col, icon, row, text};
use serde_json::{Map, Value, json};
use session_view::dock::{Variant, button};
use session_view::palette::Pal;

use crate::panels::{faint, local_zone, schedule_words};
use crate::servers::Open;
use crate::settings::{card, item};
use crate::text::{plural, t};
use crate::{Host, Incoming, shell};

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Links {
    /// The linked bots of each server read so far, under [`place`].
    known: BTreeMap<String, Vec<Known>>,
    /// Why the window moves to another server, and to which.
    going: Option<(String, Why)>,
    /// A bot brought here that has no bot of its own here yet: the person picks one.
    carry: Option<Carry>,
    /// Whether all of the bots are shown to pick from.
    all: bool,
    /// The bot made for it when what came after failed, so that a second try does not make another.
    made: Option<String>,
    look: Option<Look>,
    busy: bool,
    problem: Option<String>,
}

#[derive(Clone, Debug, PartialEq)]
struct Known {
    link: String,
    bot: String,
    name: String,
}

#[derive(Clone, Debug, PartialEq)]
enum Why {
    /// To open the bot with this link, by the name it has where the person comes from.
    Open { link: String, name: String },
    Bring(Box<Carry>),
}

/// A bot as the server the person comes from has it.
#[derive(Clone, Debug, PartialEq)]
pub struct Carry {
    link: String,
    from: String,
    out: ExportedTemplate,
}

/// The changes the bot's page shows.
#[derive(Clone, Debug, PartialEq)]
struct Look {
    bot: String,
    carry: Carry,
    changes: BotChanges,
    /// The changes read whole, by their place in the list.
    whole: Vec<usize>,
}

/// How many bots are offered before all are asked for.
const FIRST: usize = 6;

/// What a bot here would become, or became.
pub struct Looked {
    bot: String,
    carry: Carry,
    changes: BotChanges,
    /// The bot as it is after a change.
    now: Option<Bot>,
    /// What was made when it is new.
    made: Option<Created>,
}

/// What a server answered to these pages.
pub enum Got {
    /// The links of the server at this place; none from one that has no links.
    List(String, Option<Vec<LinkedBot>>),
    Ready(Open, String, Box<Carry>),
    Looked(Box<Looked>),
    Unlinked(String),
    /// Why, and the bot that was made before it.
    Failed(String, Option<Box<Created>>),
}

/// How a server is called where the links are kept; none for one that is not in the list, as there is no going back.
fn place(open: &Open) -> Option<String> {
    match open {
        Open::Here => Some("here".into()),
        Open::Remote(id) => Some(id.clone()),
        Open::Given => None,
    }
}

fn open_of(place: &str) -> Open {
    if place == "here" { Open::Here } else { Open::Remote(place.to_owned()) }
}

impl Links {
    fn file() -> Option<PathBuf> {
        let list = super::file()?;
        let name = format!("{}-links", list.file_name()?.to_str()?);
        Some(list.with_file_name(name))
    }

    pub(super) fn load() -> Self {
        Self { known: Self::file().and_then(|f| std::fs::read_to_string(f).ok()).map(|s| parse(&s)).unwrap_or_default(), ..Self::default() }
    }

    fn save(&self) {
        let Some(file) = Self::file() else { return };
        if let Err(e) = super::write_private(&file, &render(&self.known)) {
            crate::tracing_note(&format!("where the bots are linked could not be kept: {e}"));
        }
    }

    pub(super) fn forget(&mut self, server: &str) {
        if self.known.remove(server).is_some() {
            self.save();
        }
    }

    /// The window sets off for `to`: what was open here stays behind, but for what goes along.
    pub(super) fn leaving(&mut self, to: &Open) {
        let going = self.going.take().filter(|(at, _)| place(to).as_ref() == Some(at));
        *self = Self { known: std::mem::take(&mut self.known), going, ..Self::default() };
    }

    /// The move did not come off.
    pub(super) fn stayed(&mut self) {
        self.going = None;
    }

    fn link_of(&self, place: &str, bot: &str) -> Option<&str> {
        self.known.get(place)?.iter().find(|k| k.bot == bot).map(|k| k.link.as_str())
    }

    /// Where else the bot is, as far as this app has seen: each place with the bot there.
    fn elsewhere(&self, place: &str, bot: &str) -> Vec<(&str, &Known)> {
        let Some(link) = self.link_of(place, bot) else { return vec![] };
        self.known.iter().filter(|(at, _)| *at != place).filter_map(|(at, all)| Some((at.as_str(), all.iter().find(|k| k.link == link)?))).collect()
    }
}

fn render(known: &BTreeMap<String, Vec<Known>>) -> String {
    let servers: Map<String, Value> =
        known.iter().map(|(at, all)| (at.clone(), all.iter().map(|k| json!({ "link": k.link, "bot": k.bot, "name": k.name })).collect())).collect();
    serde_json::to_string_pretty(&servers).unwrap_or_default()
}

/// As [`render`] wrote it; what cannot be read is read from the servers again.
fn parse(kept: &str) -> BTreeMap<String, Vec<Known>> {
    let field = |v: &Value, name: &str| v.get(name).and_then(Value::as_str).map(str::to_owned);
    let servers: Map<String, Value> = serde_json::from_str(kept).unwrap_or_default();
    let bots = |all: &Value| all.as_array().into_iter().flatten().filter_map(|k| Some(Known { link: field(k, "link")?, bot: field(k, "bot")?, name: field(k, "name")? })).collect();
    servers.iter().map(|(at, all)| (at.clone(), bots(all))).collect()
}

/// The other servers the bot is on, by name; for the lists.
pub(crate) fn names(s: &Host, bot: &str) -> Vec<(Open, String)> {
    let Some(here) = place(&s.open) else { return vec![] };
    s.servers.links.elsewhere(&here, bot).into_iter().map(|(at, _)| open_of(at)).map(|to| (to.clone(), s.server_name(&to))).collect()
}

impl Host {
    pub(crate) fn read_links(&self) {
        let Some(place) = place(&self.open) else { return };
        let api = self.api.clone();
        self.spawn(async move {
            let read = match api.linked_bots().await {
                Ok(l) => Some(l.bots),
                // An earlier server; one that could not be asked says nothing of what it has.
                Err(e) if format!("{e:#}").contains("(404") => None,
                Err(_) => return None,
            };
            Some(Incoming::Links(Got::List(place, read)))
        });
    }

    fn ask_links(&mut self, work: impl std::future::Future<Output = Got> + Send + 'static) {
        let d = &mut self.servers.links;
        d.busy = true;
        d.problem = None;
        self.spawn(async move { Some(Incoming::Links(work.await)) });
    }

    pub(crate) fn links_got(&mut self, got: Got) {
        match got {
            Got::List(at, read) => {
                let named = read.as_ref().map(|list| {
                    let bots = self.store.bots();
                    list.iter().filter_map(|l| Some(Known { link: l.link.clone(), bot: l.bot.clone(), name: bots.iter().find(|b| b.id == l.bot)?.name.clone() })).collect()
                });
                let d = &mut self.servers.links;
                let before = d.known.get(&at).cloned();
                match &named {
                    Some(list) => d.known.insert(at.clone(), Vec::clone(list)),
                    None => d.known.remove(&at),
                };
                if before != named {
                    d.save();
                }
                if let Some((_, why)) = self.servers.links.going.take_if(|(to, _)| *to == at) {
                    self.links_arrived(why, read.is_some());
                }
            }
            Got::Ready(to, bot, carry) => {
                let name = self.store.bots().iter().find(|b| b.id == bot).map(|b| b.name.clone()).unwrap_or_default();
                let here = place(&self.open);
                let d = &mut self.servers.links;
                d.busy = false;
                if let Some(list) = here.and_then(|at| d.known.get_mut(&at)).filter(|l| l.iter().all(|k| k.bot != bot)) {
                    list.push(Known { link: carry.link.clone(), bot, name });
                    d.save();
                }
                d.going = place(&to).map(|at| (at, Why::Bring(carry)));
                self.open_server(to);
            }
            Got::Looked(looked) => {
                let Looked { bot, carry, changes, now, made } = *looked;
                if let Some(made) = made {
                    self.bot_made_here(made);
                }
                // Its page is read from here at once, before the change comes over the live feed.
                if let Some(bot) = now {
                    self.store.apply(ServerMsg::Bot { rev: 0, bot });
                }
                let d = &mut self.servers.links;
                d.busy = false;
                d.carry = None;
                d.made = None;
                d.look = Some(Look { bot: bot.clone(), carry, changes, whole: vec![] });
                self.open_bot_servers(&bot);
            }
            Got::Unlinked(bot) => {
                let here = place(&self.open);
                let d = &mut self.servers.links;
                d.busy = false;
                d.look = None;
                if let Some(list) = here.and_then(|at| d.known.get_mut(&at)) {
                    list.retain(|k| k.bot != bot);
                }
                d.save();
                self.say(t!("linked_unlinked"), None);
            }
            Got::Failed(why, made) => {
                let d = &mut self.servers.links;
                d.busy = false;
                d.problem = Some(why);
                if let Some(made) = made {
                    d.made = Some(made.bot.id.clone());
                    self.bot_made_here(*made);
                }
                // Part of it may have been done.
                self.read_links();
            }
        }
    }

    fn bot_made_here(&mut self, made: Created) {
        self.store.apply(ServerMsg::Bot { rev: 0, bot: made.bot });
        self.store.apply(ServerMsg::Chat { rev: 0, chat: made.chat });
    }

    /// The server the person set off for has said which of its bots are linked.
    fn links_arrived(&mut self, why: Why, has_links: bool) {
        let bot_with = |s: &Host, link: &str| {
            let at = place(&s.open)?;
            s.servers.links.known.get(&at)?.iter().find(|k| k.link == link).map(|k| k.bot.clone())
        };
        match why {
            Why::Open { link, name } => match bot_with(self, &link) {
                Some(bot) => self.open_bot_chat(&bot),
                None => self.say(t!("linked_gone", name = name), None),
            },
            Why::Bring(_) if !has_links => self.say(t!("linked_too_old"), None),
            Why::Bring(carry) => match bot_with(self, &carry.link) {
                Some(bot) => {
                    self.open_bot_servers(&bot);
                    self.match_bot(bot, *carry, None);
                }
                None => {
                    self.servers.links.carry = Some(*carry);
                    self.open_settings();
                    self.open_tab(crate::panels::Tab::Connection);
                }
            },
        }
    }

    /// Goes to where else the bot is, and opens it there.
    pub(crate) fn open_bot_on(&mut self, bot: &str, to: Open) {
        let link = place(&self.open).and_then(|here| self.servers.links.link_of(&here, bot).map(str::to_owned));
        let name = self.store.bots().iter().find(|b| b.id == bot).map(|b| b.name.clone()).unwrap_or_default();
        self.menu = None;
        if let (Some(link), Some(at)) = (link, place(&to)) {
            self.servers.links.going = Some((at, Why::Open { link, name }));
            self.open_server(to);
        }
    }

    /// Reads the bot as it is here and goes with it to another server.
    fn bring_bot_to(&mut self, bot: String, to: Open) {
        if self.servers.links.busy || self.switching {
            return;
        }
        let (api, from) = (self.api.clone(), self.server_name(&self.open));
        self.ask_links(async move {
            let read = async {
                let link = api.link_bot(&bot, None).await?.link;
                anyhow::Ok(Carry { link, from, out: api.bot_definition(&bot).await? })
            };
            match read.await {
                Ok(carry) => Got::Ready(to, bot, Box::new(carry)),
                Err(e) => Got::Failed(t!("ui_failed", error = format!("{e:#}")), None),
            }
        });
    }

    fn match_bot(&mut self, bot: String, carry: Carry, seen: Option<String>) {
        if self.servers.links.busy {
            return;
        }
        let api = self.api.clone();
        self.ask_links(async move {
            match api.match_bot(&bot, &given(&carry, seen)).await {
                Ok(changes) => {
                    let now = after(&api, &bot, &changes).await;
                    Got::Looked(Box::new(Looked { bot, carry, changes, now, made: None }))
                }
                Err(e) => Got::Failed(t!("ui_failed", error = format!("{e:#}")), None),
            }
        });
    }

    /// The bot brought here is this one, or a new one when none is named. An existing one changes only once the person
    /// has looked; a new one has nothing to lose.
    fn carried_is(&mut self, bot: Option<String>) {
        let d = &self.servers.links;
        let Some(carry) = d.carry.clone().filter(|_| !d.busy) else { return };
        let (api, fresh) = (self.api.clone(), bot.is_none());
        let bot = bot.or_else(|| d.made.clone());
        // A link without another end, left from a move that was not finished, would keep the bot from this one.
        let old = place(&self.open).is_some_and(|here| bot.as_deref().is_some_and(|b| d.link_of(&here, b).is_some_and(|l| l != carry.link)));
        self.ask_links(async move {
            let mut made = None;
            let done = async {
                let id = match bot {
                    Some(id) => id,
                    None => {
                        let a = carry.out.template.agents.first().cloned().unwrap_or_default();
                        let new = CreateBot { name: a.name, avatar: a.avatar, color: a.color, ..Default::default() };
                        made.insert(api.create_bot(&new).await?).bot.id.clone()
                    }
                };
                if old {
                    api.unlink_bot(&id).await?;
                }
                api.link_bot(&id, Some(carry.link.clone())).await?;
                let mut changes = api.match_bot(&id, &given(&carry, None)).await?;
                if fresh && !changes.changes.is_empty() {
                    changes = api.match_bot(&id, &given(&carry, Some(changes.seen))).await?;
                }
                anyhow::Ok((id, changes))
            }
            .await;
            match done {
                Ok((id, changes)) => {
                    let now = after(&api, &id, &changes).await;
                    Got::Looked(Box::new(Looked { bot: id, carry, changes, now, made }))
                }
                Err(e) => Got::Failed(t!("ui_failed", error = format!("{e:#}")), made.map(Box::new)),
            }
        });
    }

    fn unlink_bot(&mut self, bot: String) {
        let api = self.api.clone();
        self.ask_links(async move {
            match api.unlink_bot(&bot).await {
                Ok(()) => Got::Unlinked(bot),
                Err(e) => Got::Failed(t!("ui_failed", error = format!("{e:#}")), None),
            }
        });
    }
}

/// The bot once it was changed.
async fn after(api: &client::Api, bot: &str, changes: &BotChanges) -> Option<Bot> {
    if !changes.done {
        return None;
    }
    api.state().await.ok()?.bots.into_iter().find(|b| b.id == bot)
}

fn given(carry: &Carry, seen: Option<String>) -> MatchBot {
    MatchBot { link: carry.link.clone(), template: carry.out.template.clone(), timezone: Some(local_zone()), seen }
}

/// In a few words, for the row on the bot's page; none on a server without links, and none where there is neither
/// another server nor a link.
pub(crate) fn of_bot(s: &Host, bot: &str) -> Option<String> {
    let here = place(&s.open)?;
    let d = &s.servers.links;
    d.known.get(&here)?;
    let other = !s.servers.remotes.is_empty();
    let linked = d.link_of(&here, bot).is_some();
    let names: Vec<String> = names(s, bot).into_iter().map(|(_, n)| n).collect();
    (other || linked).then(|| if names.is_empty() { t!("linked_only_here").to_owned() } else { names.join(", ") })
}

fn address(s: &Host, at: &Open) -> Option<String> {
    let Open::Remote(id) = at else { return None };
    s.servers.remotes.iter().find(|r| &r.id == id).map(super::Remote::shown_address)
}

/// The bot's page of it: what is being brought to it, where else it is, and the servers it can go to.
pub(crate) fn page(s: &Host, p: &Pal, bot: &str) -> Option<Vec<El>> {
    let here = place(&s.open)?;
    let d = &s.servers.links;
    d.known.get(&here)?;
    let mut out = vec![];
    out.extend(d.problem.as_ref().map(|why| crate::botpage::note(p, "linked-problem", why)));
    if let Some(look) = d.look.as_ref().filter(|l| l.bot == bot) {
        out.extend(changes(p, look, d.busy));
    }
    let live = !d.busy && !s.switching;
    let there = d.elsewhere(&here, bot);
    let rows: Vec<El> = there
        .iter()
        .map(|(at, known)| {
            let to = open_of(at);
            let hint = [address(s, &to), Some(t!("linked_named", name = known.name))].into_iter().flatten().collect::<Vec<_>>().join(" · ");
            let (b, go) = (bot.to_owned(), to.clone());
            let open = button(p, &format!("linked-open-{at}"), t!("linked_open"), Variant::Neutral, None, live).on_press(move |s: &mut Host| s.open_bot_on(&b, go.clone()));
            let (b, go) = (bot.to_owned(), to.clone());
            let bring = button(p, &format!("linked-bring-{at}"), t!("linked_bring"), Variant::Ghost, None, live).on_press(move |s: &mut Host| s.bring_bot_to(b.clone(), go.clone()));
            item(p, &format!("linked-{at}"), Some(mark(p, &to)), s.server_name(&to), Some(hint), vec![bring, open])
        })
        .collect();
    if !rows.is_empty() {
        out.push(card(p, "linked-there", Some(t!("linked_there")), Some(t!("linked_there_hint").into()), rows));
    }
    let free: Vec<El> = std::iter::once("here".to_owned())
        .chain(s.servers.remotes.iter().map(|r| r.id.clone()))
        .filter(|at| *at != here && there.iter().all(|(t, _)| t != at))
        .map(|at| {
            let (to, b) = (open_of(&at), bot.to_owned());
            let go = to.clone();
            let bring = button(p, &format!("linked-add-{at}"), t!("linked_add"), Variant::Neutral, None, live).on_press(move |s: &mut Host| s.bring_bot_to(b.clone(), go.clone()));
            item(p, &format!("linked-free-{at}"), Some(mark(p, &to)), s.server_name(&to), address(s, &to), vec![bring])
        })
        .collect();
    if !free.is_empty() {
        out.push(card(p, "linked-free", Some(t!("linked_free")), Some(t!("linked_free_hint").into()), free));
    }
    if d.link_of(&here, bot).is_some() {
        let b = bot.to_owned();
        let drop = button(p, "linked-drop", t!("linked_unlink"), Variant::GhostMuted, None, live).on_press(move |s: &mut Host| s.unlink_bot(b.clone()));
        out.push(card(p, "linked-end", None, None, vec![item(p, "linked-end-row", None, t!("linked_unlink_title"), Some(t!("linked_unlink_hint").into()), vec![drop])]));
    }
    Some(out)
}

fn mark(p: &Pal, at: &Open) -> El {
    let what = if *at == Open::Here { &shell::MONITOR } else { &shell::SERVER };
    rune::el().key("mark").w(36.0).h(36.0).radius(10.0).fill(p.layer3).center().child(icon(what, 18.0).color(p.text))
}

fn notes(p: &Pal, key: &str, title: &str, list: &[String]) -> Option<El> {
    let rows = list.iter().enumerate().map(|(i, l)| item(p, &format!("{key}-{i}"), None, l.clone(), None, vec![])).collect();
    (!list.is_empty()).then(|| card(p, key, Some(title), None, rows))
}

fn changes(p: &Pal, look: &Look, busy: bool) -> Vec<El> {
    let (c, from) = (&look.changes, &look.carry.from);
    let title = match (c.done, c.changes.is_empty()) {
        (true, _) => t!("linked_done", server = from),
        (_, true) => t!("linked_same", server = from),
        _ => t!("linked_changes", server = from),
    };
    let close = |words| button(p, "linked-close", words, Variant::Ghost, None, !busy).on_press(|s: &mut Host| s.servers.links.look = None);
    // What is to be decided comes before a list that may be long.
    let head = if c.done || c.changes.is_empty() {
        let words = if c.changes.is_empty() { t!("linked_same_hint").to_owned() } else { plural!("linked_made", c.changes.len()) };
        item(p, "linked-head", None, words, None, vec![close(t!("teams_done"))])
    } else {
        let words = if busy { t!("linked_applying") } else { t!("linked_apply") };
        let apply = button(p, "linked-apply", words, Variant::Submit, None, !busy).on_press(|s: &mut Host| {
            if let Some(look) = s.servers.links.look.clone() {
                s.match_bot(look.bot, look.carry, Some(look.changes.seen));
            }
        });
        item(p, "linked-head", None, plural!("linked_count", c.changes.len()), Some(t!("linked_changes_hint").into()), vec![close(t!("settings_cancel")), apply])
    };
    let rows = std::iter::once(head).chain(c.changes.iter().enumerate().map(|(i, x)| change(p, look, i, x))).collect();
    let mut out = vec![card(p, "linked-changes", Some(&title), None, rows)];
    out.extend(notes(p, "linked-notes", t!("linked_notes"), &c.notes));
    out.extend(notes(p, "linked-left", t!("linked_left"), &look.carry.out.left));
    out
}

fn part_words(part: BotPart) -> &'static str {
    match part {
        BotPart::Name => t!("botpage_name"),
        BotPart::Description => t!("linked_part_description"),
        BotPart::Instructions => t!("botpage_instructions"),
        BotPart::Face => t!("botpage_look"),
        BotPart::Engine => t!("botpage_model"),
        BotPart::Browser => t!("linked_part_browser"),
        BotPart::Approval => t!("linked_part_approval"),
        BotPart::Reviewer => t!("linked_part_reviewer"),
        BotPart::Rules => t!("linked_part_rules"),
        BotPart::Labels => t!("linked_part_labels"),
        BotPart::Skill => t!("linked_part_skill"),
        BotPart::Routine => t!("linked_part_routine"),
        BotPart::Unknown => t!("linked_part_other"),
    }
}

/// One side of a change as the person reads it.
fn side(part: BotPart, words: Option<&String>, schedule: Option<&Schedule>) -> String {
    let words = words.map(String::as_str).unwrap_or_default();
    let words = match (part, words) {
        (BotPart::Approval, "ask") => t!("teams_gate_ask").to_owned(),
        (BotPart::Approval, "auto") => t!("teams_gate_auto").to_owned(),
        (BotPart::Approval, "plan") => t!("teams_gate_plan").to_owned(),
        (BotPart::Approval, _) => t!("linked_approval_free").to_owned(),
        (BotPart::Rules, rules) => crate::discover_teams::rules(&rules.lines().map(str::to_owned).collect::<Vec<_>>()),
        (_, words) => words.to_owned(),
    };
    schedule.map(schedule_words).into_iter().chain((!words.is_empty()).then_some(words)).collect::<Vec<_>>().join("\n")
}

/// A change in a line, which opens to what is there and what comes.
fn change(p: &Pal, look: &Look, i: usize, c: &BotChange) -> El {
    let before = side(c.part, c.before.as_ref(), c.schedule_before.as_ref());
    let after = side(c.part, c.after.as_ref(), c.schedule_after.as_ref());
    let name = match &c.name {
        Some(name) => format!("{}: {name}", part_words(c.part)),
        None => part_words(c.part).to_owned(),
    };
    let fresh = c.before.is_none() && c.name.is_some();
    // Nothing to read of a face or a browser; the approval of a bot that asks nothing is said all the same.
    let told = c.before.is_some() || c.after.is_some();
    let hint = if fresh { t!("linked_new").to_owned() } else if told { after.lines().next().unwrap_or(t!("linked_emptied")).to_owned() } else { String::new() };
    let open = look.whole.contains(&i);
    let chevron = told.then(|| icon(if open { &shell::CHEVRON_DOWN } else { &shell::CHEVRON_RIGHT }, 16.0).color(p.muted));
    let head = item(p, &format!("linked-change-{i}-head"), None, name.clone(), Some(hint).filter(|h| !h.is_empty()), chevron.into_iter().collect());
    if !told {
        return head;
    }
    let mut out = col().key(format!("linked-change-{i}")).w_full().child(head.role("button").label(name).radius(16.0).hover(p.layer2).on_press(move |s: &mut Host| {
        if let Some(look) = &mut s.servers.links.look {
            if look.whole.contains(&i) { look.whole.retain(|w| *w != i) } else { look.whole.push(i) }
        }
    }));
    if open {
        let block = |key: &str, title: &'static str, words: String| {
            let words = if words.is_empty() { t!("linked_nothing_there").to_owned() } else { words };
            col().key(key.to_owned()).w_full().gap(4.0).child(faint(p, title)).child(text(words).color(p.text).selectable(true).wrap())
        };
        let was = (!fresh).then(|| block("before", if look.changes.done { t!("linked_was") } else { t!("linked_now") }, before));
        let will = block("after", if look.changes.done { t!("linked_is") } else { t!("linked_will") }, after);
        out = out.child(col().key("whole").w_full().px(16.0).pb(16.0).gap(12.0).children(was).child(will));
    }
    out
}

/// On the server a bot was brought to, first on the page of servers: which bot here it is.
pub(crate) fn arrival(s: &Host, p: &Pal) -> Vec<El> {
    let d = &s.servers.links;
    let Some(carry) = &d.carry else { return vec![] };
    let here = place(&s.open).unwrap_or_default();
    let name = carry.out.template.agents.first().map(|a| a.name.clone()).unwrap_or_default();
    // The likeliest first; a name alone never makes two bots one.
    let mut bots: Vec<&Bot> = crate::discover::own_bots(s).into_iter().filter(|b| !b.assistant).collect();
    bots.sort_by_key(|b| crate::discover::fold(&b.name) != crate::discover::fold(&name));
    let new = button(p, "linked-as-new", t!("linked_as_new_button"), Variant::Submit, None, !d.busy).on_press(|s: &mut Host| s.carried_is(None));
    let mut rows = vec![item(p, "linked-as-new-row", None, t!("linked_as_new"), Some(t!("linked_as_new_hint").into()), vec![new])];
    let shown = if d.all { bots.len() } else { FIRST };
    rows.extend(bots.iter().take(shown).map(|b| {
        // One that is a bot of another server already is said to be so, as it would be missed from the list.
        let taken = d.elsewhere(&here, &b.id).first().map(|(at, _)| t!("linked_taken", server = s.server_name(&open_of(at))));
        let id = b.id.clone();
        let this = button(p, &format!("linked-as-{}", b.id), t!("linked_as_this"), Variant::Neutral, None, !d.busy && taken.is_none()).on_press(move |s: &mut Host| s.carried_is(Some(id.clone())));
        let hint = taken.or_else(|| b.description.clone()).filter(|d| !d.is_empty());
        item(p, &format!("linked-as-{}-row", b.id), Some(shell::avatar(b, 36.0)), b.name.clone(), hint, vec![this])
    }));
    if bots.len() > shown {
        rows.push(row().key("linked-all-row").w_full().px(16.0).py(12.0).child(
            button(p, "linked-all", &plural!("linked_all", bots.len()), Variant::Neutral, None, true).on_press(|s: &mut Host| s.servers.links.all = true),
        ));
    }
    let cancel = button(p, "linked-cancel", t!("settings_cancel"), Variant::Ghost, None, !d.busy).on_press(|s: &mut Host| s.servers.links.carry = None);
    let mut out: Vec<El> = d.problem.iter().map(|why| crate::botpage::note(p, "linked-problem", why)).collect();
    out.push(card(p, "linked-pick", Some(&t!("linked_pick", name = name, server = carry.from)), Some(t!("linked_pick_hint").into()), rows));
    out.push(row().key("linked-pick-ways").child(cancel));
    out
}

/// Beside a bot's name in the list, for one that is on other servers too.
pub(crate) fn badge(s: &Host, p: &Pal, bot: &str) -> Option<El> {
    let names = names(s, bot);
    let label = match names.as_slice() {
        [] => return None,
        [(_, one)] => t!("linked_also_on", server = one),
        more => plural!("linked_also_on_many", more.len()),
    };
    Some(rune::el().key("linked").label(label).child(icon(&shell::SERVER, 13.0).color(p.faint)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn known(link: &str, bot: &str) -> Known {
        Known { link: link.into(), bot: bot.into(), name: bot.into() }
    }

    #[test]
    fn a_bot_is_elsewhere_by_its_link_and_never_by_its_name() {
        let mut d = Links { known: BTreeMap::from([("here".into(), vec![known("l1", "books")]), ("a".into(), vec![known("l1", "accounts"), known("l2", "books")])]), ..Default::default() };
        assert_eq!(d.elsewhere("here", "books").iter().map(|(at, k)| (*at, k.bot.as_str())).collect::<Vec<_>>(), [("a", "accounts")]);
        assert!(d.elsewhere("a", "books").is_empty() && d.elsewhere("here", "accounts").is_empty());
        d.known.remove("a");
        assert!(d.elsewhere("here", "books").is_empty(), "a server taken off the list is not offered");
    }

    #[test]
    fn what_a_move_is_for_goes_only_where_the_person_set_off_to() {
        let why = Why::Open { link: "l1".into(), name: "books".into() };
        let mut d = Links { going: Some(("a".into(), why.clone())), problem: Some("x".into()), ..Default::default() };
        d.leaving(&Open::Remote("a".into()));
        assert_eq!((d.going.clone(), d.problem.clone()), (Some(("a".into(), why)), None));
        d.leaving(&Open::Here);
        assert_eq!(d.going, None);
    }

    #[test]
    fn what_is_kept_of_the_servers_comes_back_as_it_was_written() {
        let all = BTreeMap::from([("here".to_owned(), vec![known("l1", "books")]), ("a".to_owned(), vec![])]);
        assert_eq!(parse(&render(&all)), all);
        assert!(parse("not json").is_empty());
    }
}
