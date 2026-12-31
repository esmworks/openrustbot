//! Whom a bot gives work to, on its page: the labels it goes by, the bots and labels it may give work to and how, and
//! the bot that gets its work when it cannot go on. Each change is kept as it is made.

use crate::panels::Loaded;
use crate::settings::{card, item};
use crate::text::{plural, t};
use crate::{Host, Incoming, shell};
use protocol::{Bot, DelegateTo, DelegateWay, Delegation, DelegationPage, EscalateOn, Escalation};
use rune::{El, TextEdit, Tx, col, el, icon, row, spacer};
use rune_kit::{Select, SelectAppearance, SelectOption};
use session_view::dock::{Variant, button};
use session_view::palette::Pal;

/// The lines shown until all are asked for.
const FIRST: usize = 6;
const NOBODY: &str = "nobody";
const WAYS: [DelegateWay; 3] = [DelegateWay::Ask, DelegateWay::Send, DelegateWay::Task];
const REASONS: [EscalateOn; 3] = [EscalateOn::Limit, EscalateOn::Failed, EscalateOn::Timeout];

#[derive(Default)]
pub struct Page {
    /// The bot the rest is of.
    bot: String,
    /// None until read, for a bot of someone else's, and on a server that has no such rules.
    page: Option<DelegationPage>,
    labels: TextEdit,
    /// The order the list was read in, what is picked first: a change moves no line from under the pointer.
    order: Vec<Whom>,
    all: bool,
    opened: Option<Whom>,
    choosing: bool,
    /// Counts the changes sent, so that an answer to an earlier one does not undo a later one on the screen.
    sent: u32,
}

/// What a line of the list names.
#[derive(Debug, Clone, PartialEq)]
enum Whom {
    Label(String),
    Bot(String),
}

impl Whom {
    fn names(&self, t: &DelegateTo) -> bool {
        match self {
            Whom::Label(l) => t.label.as_deref() == Some(l),
            Whom::Bot(id) => t.bot.as_deref() == Some(id),
        }
    }

    fn line(&self) -> DelegateTo {
        match self {
            Whom::Label(l) => DelegateTo { label: Some(l.clone()), ..Default::default() },
            Whom::Bot(id) => DelegateTo { bot: Some(id.clone()), ..Default::default() },
        }
    }
}

fn split(text: &str) -> Vec<String> {
    text.split(',').map(str::trim).filter(|l| !l.is_empty()).map(str::to_owned).collect()
}

/// The ways after one is switched; every way is kept as an empty list, and none at all takes the line out.
fn switched(ways: &[DelegateWay], way: DelegateWay) -> Option<Vec<DelegateWay>> {
    let open = |w: DelegateWay| ways.is_empty() || ways.contains(&w);
    let left: Vec<DelegateWay> = WAYS.into_iter().filter(|w| open(*w) != (*w == way)).collect();
    match left.len() {
        0 => None,
        n if n == WAYS.len() => Some(vec![]),
        _ => Some(left),
    }
}

fn way_name(way: DelegateWay) -> &'static str {
    match way {
        DelegateWay::Send => t!("delegation_send"),
        DelegateWay::Task => t!("delegation_task"),
        _ => t!("delegation_ask"),
    }
}

pub(crate) fn line_summary(line: Option<&DelegateTo>) -> String {
    let Some(line) = line else { return t!("delegation_closed").to_owned() };
    let ways = if line.ways.is_empty() { t!("delegation_every_way").to_owned() } else { line.ways.iter().map(|w| way_name(*w)).collect::<Vec<_>>().join(" · ") };
    if line.ask_first { format!("{ways} · {}", t!("delegation_asks_first")) } else { ways }
}

/// In a few words, for the row on the bot's page; none where there is nothing to show.
pub(crate) fn of_bot(s: &Host, bot: &str) -> Option<String> {
    let rule = &s.bot_rules.delegation.page.as_ref().filter(|_| s.bot_rules.delegation.bot == bot)?.rule;
    Some(match (rule.limited, rule.to.len()) {
        (false, _) => t!("delegation_any").to_owned(),
        (true, 0) => t!("delegation_none").to_owned(),
        (true, n) => plural!("delegation_some", n),
    })
}

/// The bot's page of it.
pub(crate) fn page(s: &Host, p: &Pal, bot: &str) -> Option<Vec<El>> {
    let d = &s.bot_rules.delegation;
    let read = d.page.as_ref().filter(|_| d.bot == bot)?;
    let others: Vec<&Bot> = s.store.bots().iter().filter(|b| b.id != bot && b.archived != Some(true)).collect();
    Some(vec![labels(s, p, &read.rule), whom(d, p, read, &others), instead(d, p, &read.rule, &others)])
}

fn labels(s: &Host, p: &Pal, rule: &Delegation) -> El {
    use crate::botpage::{input, labelled, parts::block};
    let changed = split(&s.bot_rules.delegation.labels.text) != rule.labels;
    let field = input(p, "delegation-labels", t!("delegation_labels"), t!("delegation_labels_example"), &s.bot_rules.delegation.labels, false, |s| &mut s.bot_rules.delegation.labels);
    let line = row()
        .key("delegation-labels-row")
        .w_full()
        .gap(8.0)
        .center_y()
        .child(el().key("delegation-labels-field").grow(1.0).shrink().min_w(0.0).child(field))
        .child(button(p, "delegation-labels-save", t!("botpage_save"), Variant::Submit, None, changed).on_press(|s: &mut Host| {
            let labels = split(&s.bot_rules.delegation.labels.text);
            s.change_delegation(|r| r.labels = labels);
        }));
    card(p, "delegation-labels-card", None, None, vec![block("labels", labelled(p, "delegation-labels", t!("delegation_labels"), Some(t!("delegation_labels_hint"))).child(line))])
}

fn rule_line(p: &Pal, key: &str) -> El {
    el().key(key.to_owned()).w_full().h(1.0).fill(p.border_muted)
}

fn whom(d: &Page, p: &Pal, read: &DelegationPage, others: &[&Bot]) -> El {
    use crate::botpage::parts::switch_row;
    let limited = read.rule.limited;
    let mut rows = vec![
        switch_row(p, "delegation-limited", t!("delegation_limit"), t!("delegation_limit_hint"), limited).on_press(move |s: &mut Host| s.change_delegation(|r| r.limited = !limited)),
    ];
    if limited {
        // A label no bot has any more still stands in the rule, so it stays in sight.
        let mut names: Vec<String> = read.known_labels.clone();
        names.extend(read.rule.to.iter().filter_map(|t| t.label.clone()).filter(|l| !read.known_labels.contains(l)));
        let mut list: Vec<(String, Whom)> =
            names.into_iter().map(|l| (t!("delegation_label", label = l), Whom::Label(l))).chain(others.iter().map(|b| (b.name.clone(), Whom::Bot(b.id.clone())))).collect();
        list.sort_by_key(|(_, w)| d.order.iter().position(|o| o == w).unwrap_or(usize::MAX));
        let count = list.len();
        let shown = if d.all { count } else { FIRST.min(count) };
        rows.extend(list.into_iter().take(shown).enumerate().map(|(i, (name, whom))| {
            let line = read.rule.to.iter().find(|t| whom.names(t));
            let words = match (&whom, line) {
                (Whom::Bot(id), None) => by_label(read, id).unwrap_or_else(|| line_summary(None)),
                _ => line_summary(line),
            };
            whom_line(d, p, i, name, whom, line, words)
        }));
        if shown < count {
            rows.push(crate::settings::note_rows::more(p, "delegation-all", t!("access_all", count = count), |s| s.bot_rules.delegation.all = true));
        }
    }
    card(p, "delegation-whom", Some(t!("delegation_whom")), None, rows)
}

/// How a bot not named itself is open by a label it has.
fn by_label(read: &DelegationPage, bot: &str) -> Option<String> {
    let labels = &read.labelled.iter().find(|b| b.bot == bot)?.labels;
    let line = read.rule.to.iter().find(|t| t.label.as_ref().is_some_and(|l| labels.iter().any(|have| have.to_lowercase() == l.to_lowercase())))?;
    Some(t!("delegation_by_label", label = line.label.as_deref().unwrap_or_default(), ways = line_summary(Some(line))))
}

fn whom_line(d: &Page, p: &Pal, i: usize, name: String, whom: Whom, line: Option<&DelegateTo>, words: String) -> El {
    use crate::botpage::parts::switch_row;
    let open = d.opened.as_ref() == Some(&whom);
    let turned = icon(&shell::CHEVRON_DOWN, 16.0).color(p.muted).rotate(if open { std::f32::consts::PI } else { 0.0 });
    let key = format!("delegate-{i}");
    let pressed = whom.clone();
    let head = item(p, &format!("{key}-head"), None, name.clone(), Some(words), vec![turned])
        .role("button")
        .label(name)
        .hover(p.layer2)
        .on_press(move |s: &mut Host| s.bot_rules.delegation.opened = (s.bot_rules.delegation.opened.as_ref() != Some(&pressed)).then(|| pressed.clone()));
    let mut out = col().key(key.clone()).w_full().child(head);
    if !open {
        return out;
    }
    for way in WAYS {
        let on = line.is_some_and(|l| l.ways.is_empty() || l.ways.contains(&way));
        let whom = whom.clone();
        let hint = match way {
            DelegateWay::Send => t!("delegation_send_hint"),
            DelegateWay::Task => t!("delegation_task_hint"),
            _ => t!("delegation_ask_hint"),
        };
        let name = way_name(way);
        out = out.child(rule_line(p, &format!("{key}-{way:?}-rule"))).child(switch_row(p, &format!("{key}-{way:?}"), name, hint, on).on_press(move |s: &mut Host| {
            let whom = whom.clone();
            s.change_delegation(move |r| switch_way(r, &whom, way));
        }));
    }
    if let Some(on) = line.map(|l| l.ask_first) {
        out = out.child(rule_line(p, &format!("{key}-first-rule"))).child(switch_row(p, &format!("{key}-first"), t!("delegation_ask_first"), t!("delegation_ask_first_hint"), on).on_press(
            move |s: &mut Host| {
                let whom = whom.clone();
                s.change_delegation(move |r| r.to.iter_mut().filter(|t| whom.names(t)).for_each(|t| t.ask_first = !on));
            },
        ));
    }
    out
}

fn switch_way(rule: &mut Delegation, whom: &Whom, way: DelegateWay) {
    let Some(i) = rule.to.iter().position(|t| whom.names(t)) else {
        rule.to.push(DelegateTo { ways: vec![way], ..whom.line() });
        return;
    };
    match rule.to.get(i).map(|t| switched(&t.ways, way)) {
        Some(Some(ways)) => {
            if let Some(t) = rule.to.get_mut(i) {
                t.ways = ways;
            }
        }
        _ => {
            rule.to.remove(i);
        }
    }
}

fn instead(d: &Page, p: &Pal, rule: &Delegation, others: &[&Bot]) -> El {
    use crate::botpage::{labelled, parts::block, parts::switch_row};
    let mut options = vec![SelectOption::new(NOBODY, t!("delegation_instead_nobody"))];
    options.extend(others.iter().map(|b| SelectOption::new(b.id.clone(), b.name.clone())));
    let now = rule.escalate.as_ref().map_or(NOBODY, |e| e.bot.as_str());
    let select = Select::options("delegation-instead", &options)
        .label(t!("delegation_instead").to_owned())
        .current(Some(now))
        .appearance(SelectAppearance::Field)
        .width(320.0)
        .menu_width(320.0)
        .open(d.choosing)
        .on_toggle(|s: &mut Host| s.bot_rules.delegation.choosing = !s.bot_rules.delegation.choosing)
        .on_close(|s: &mut Host| s.bot_rules.delegation.choosing = false)
        .on_choose(|s: &mut Host, chosen: &str, _: &mut Tx| {
            s.bot_rules.delegation.choosing = false;
            let bot = (chosen != NOBODY).then(|| chosen.to_owned());
            s.change_delegation(|r| {
                // What was picked for one bot holds for the next; the first starts with what no other try will mend.
                let on = r.escalate.take().map_or_else(|| vec![EscalateOn::Failed, EscalateOn::Timeout], |e| e.on);
                r.escalate = bot.map(|bot| Escalation { bot, on });
            });
        });
    let mut trigger = el();
    crate::ui::mount(p, |k, layer| trigger = select.build(k, layer));
    let choose = row().key("delegation-instead-row").w_full().child(trigger).child(spacer());
    let mut rows = vec![block("instead", labelled(p, "delegation-instead", t!("delegation_instead"), Some(t!("delegation_instead_hint"))).child(choose))];
    if let Some(e) = &rule.escalate {
        for why in REASONS {
            let on = e.on.contains(&why);
            let (title, hint) = match why {
                EscalateOn::Limit => (t!("delegation_on_limit"), t!("delegation_on_limit_hint")),
                EscalateOn::Timeout => (t!("delegation_on_timeout"), t!("delegation_on_timeout_hint")),
                _ => (t!("delegation_on_failed"), t!("delegation_on_failed_hint")),
            };
            rows.push(switch_row(p, &format!("delegation-on-{why:?}"), title, hint, on).on_press(move |s: &mut Host| {
                s.change_delegation(|r| {
                    if let Some(e) = &mut r.escalate {
                        e.on.retain(|o| *o != why);
                        if !on {
                            e.on.push(why);
                        }
                    }
                })
            }));
        }
    }
    card(p, "delegation-instead-card", Some(t!("delegation_instead_title")), None, rows)
}

impl Host {
    /// The rules of the bot whose page opens; its owner alone gets an answer, and a server from before them has none.
    pub(crate) fn load_delegation(&mut self, bot: &str) {
        self.bot_rules.delegation = Page { bot: bot.to_owned(), ..Default::default() };
        let (api, bot) = (self.api.clone(), bot.to_owned());
        self.spawn(async move { api.delegation(&bot).await.ok().map(|page| Incoming::Delegation(bot, 0, page)) });
    }

    fn change_delegation(&mut self, change: impl FnOnce(&mut Delegation)) {
        let d = &mut self.bot_rules.delegation;
        let Some(page) = &mut d.page else { return };
        let before = page.rule.clone();
        change(&mut page.rule);
        d.sent += 1;
        let (api, bot, rule, sent) = (self.api.clone(), d.bot.clone(), page.rule.clone(), d.sent);
        self.spawn(async move {
            Some(match api.set_delegation(&bot, &rule).await {
                Ok(page) => Incoming::Delegation(bot, sent, page),
                Err(e) => Incoming::DelegationRefused(bot, sent, before, Loaded::Failed(t!("ui_failed", error = format!("{e:#}")))),
            })
        });
    }

    pub(crate) fn delegation_read(&mut self, bot: &str, sent: u32, read: DelegationPage) {
        let d = &mut self.bot_rules.delegation;
        // An answer that comes after another bot's page opened, or after a later change, is of no use.
        if d.bot != bot || d.sent != sent {
            return;
        }
        if d.page.as_ref().is_none_or(|p| split(&d.labels.text) == p.rule.labels) {
            d.labels = TextEdit::new(read.rule.labels.join(", "));
        }
        if sent == 0 {
            d.order = read.rule.to.iter().filter_map(|t| t.label.clone().map(Whom::Label).or_else(|| t.bot.clone().map(Whom::Bot))).collect();
        }
        d.page = Some(read);
    }

    /// A change the server did not take is taken back on the screen.
    pub(crate) fn delegation_refused(&mut self, bot: &str, sent: u32, before: Delegation) {
        let d = &mut self.bot_rules.delegation;
        if d.bot == bot
            && d.sent == sent
            && let Some(page) = &mut d.page
        {
            page.rule = before;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_goes_with_its_last_way_and_every_way_is_an_empty_list() {
        let mut rule = Delegation::default();
        let bot = Whom::Bot("b".into());
        switch_way(&mut rule, &bot, DelegateWay::Ask);
        assert_eq!(rule.to[0].ways, [DelegateWay::Ask]);
        switch_way(&mut rule, &bot, DelegateWay::Send);
        switch_way(&mut rule, &bot, DelegateWay::Task);
        assert!(rule.to[0].ways.is_empty(), "all three are every way");
        switch_way(&mut rule, &bot, DelegateWay::Send);
        assert_eq!(rule.to[0].ways, [DelegateWay::Ask, DelegateWay::Task]);
        switch_way(&mut rule, &bot, DelegateWay::Ask);
        switch_way(&mut rule, &bot, DelegateWay::Task);
        assert!(rule.to.is_empty());
    }

    #[test]
    fn labels_are_read_from_what_was_typed() {
        assert_eq!(split(" books , review,, "), ["books", "review"]);
    }
}
