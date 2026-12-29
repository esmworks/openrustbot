//! Keşfet › Hazır botlar › Hazır ekipler: whole teams made at once. A team's page shows everything a file would make
//! before anything is made, as the file may be somebody else's: each bot's instructions and rules, the tasks and who
//! gets them, the routines with their steps. The person's own bots can be written out as a team too, to make the same
//! one again or on another server.

use std::path::PathBuf;

use protocol::{Catalog, ExportTemplate, TeamTemplate, TemplateAgent, TemplateAnswer, TemplateEntry, TemplateMade, TemplateRoutine, TemplateTask, UseTemplate};
use rune::tok::type_;
use rune::{El, TextEdit, TextStyle, Tx, col, el, row, text, text_input};
use session_view::dock::{Variant, button};
use session_view::palette::Pal;

use crate::botpage::{input, labelled};
use crate::discover::{back, face_of, grid, heading, own_bots, section};
use crate::panels::{faint, local_zone, schedule_words};
use crate::settings::{card, item};
use crate::text::{plural, t};
use crate::{Host, Incoming, shell};

#[derive(Default)]
pub struct Teams {
    list: Option<Vec<TemplateEntry>>,
    /// The team whose page is open, by id.
    open: Option<String>,
    /// The team was asked for before the list was read, so it is opened again once it is.
    awaited: bool,
    /// The answers to what the open team asks, in its order.
    answers: Vec<TextEdit>,
    /// Stands in for an answer whose question went away.
    stray: TextEdit,
    /// The parts of the open team read whole: `bot:<key>`, `task:<key>` or `routine:<key>`.
    whole: Vec<String>,
    /// This making of the open team: asked again after a failure, it goes on with what was begun.
    run: String,
    busy: bool,
    problem: Option<String>,
    made: Option<TemplateMade>,
    /// What the file just written left out.
    left: Vec<String>,
    /// The page that writes a team from the person's bots.
    new: Option<New>,
}

#[derive(Default)]
struct New {
    name: TextEdit,
    about: TextEdit,
    bots: Vec<String>,
    routines: bool,
    tasks: bool,
}

/// What the server answered to these pages.
pub enum Got {
    List(Vec<TemplateEntry>),
    Made(String, TemplateMade),
    /// A team kept, and what the file that made it left out.
    Kept(TemplateEntry, Vec<String>),
    Gone(String),
    Failed(String),
}

impl Host {
    pub(crate) fn ask_teams(&self) {
        let api = self.api.clone();
        // An earlier server has none; its page then shows no teams.
        self.spawn(async move { api.templates().await.ok().map(|t| Incoming::Teams(Box::new(Got::List(t.templates)))) });
    }

    fn ask_team(&mut self, work: impl std::future::Future<Output = Got> + Send + 'static) {
        let d = &mut self.discover.teams;
        d.busy = true;
        d.problem = None;
        self.spawn(async move { Some(Incoming::Teams(Box::new(work.await))) });
    }

    pub(crate) fn teams_got(&mut self, got: Got) {
        let d = &mut self.discover.teams;
        match got {
            Got::List(list) => {
                d.list = Some(list);
                // Only then: opened again at each reading, a team being made would lose its result and could be made twice.
                if let Some(id) = d.open.clone().filter(|_| d.awaited) {
                    self.open_team(&id);
                }
            }
            Got::Made(id, made) => {
                d.busy = false;
                if d.open.as_deref() == Some(&id) {
                    d.made = Some(made);
                    d.run = client::nonce();
                }
            }
            Got::Kept(entry, left) => {
                d.busy = false;
                d.new = None;
                let id = entry.id.clone();
                let list = d.list.get_or_insert_default();
                list.retain(|t| t.id != id);
                list.insert(0, entry);
                self.open_team(&id);
                self.discover.teams.left = left;
            }
            Got::Gone(id) => {
                d.busy = false;
                d.open = None;
                if let Some(list) = &mut d.list {
                    list.retain(|t| t.id != id);
                }
                self.say(t!("teams_deleted"), None);
            }
            Got::Failed(why) => {
                d.busy = false;
                d.problem = Some(why);
            }
        }
    }

    pub(crate) fn open_team(&mut self, id: &str) {
        let d = &mut self.discover.teams;
        let asked = d.list.iter().flatten().find(|t| t.id == id).map(|t| t.template.params.iter().map(|p| TextEdit::new(p.default.as_str())).collect());
        *d = Teams { list: d.list.take(), open: Some(id.to_owned()), awaited: d.list.is_none(), answers: asked.unwrap_or_default(), run: client::nonce(), ..Default::default() };
    }

    pub(crate) fn new_team(&mut self) {
        let d = &mut self.discover.teams;
        *d = Teams { list: d.list.take(), new: Some(New::default()), ..Default::default() };
    }

    fn close_team(&mut self) {
        let d = &mut self.discover.teams;
        *d = Teams { list: d.list.take(), ..Default::default() };
    }

    fn make_team(&mut self) {
        let d = &self.discover.teams;
        let Some(entry) = d.list.iter().flatten().find(|t| Some(&t.id) == d.open.as_ref()).filter(|_| !d.busy) else { return };
        let params = entry.template.params.iter().zip(&d.answers).map(|(p, a)| TemplateAnswer { key: p.key.clone(), value: a.text.clone() }).collect();
        let given = UseTemplate { run: d.run.clone(), params, timezone: Some(local_zone()) };
        let (api, id) = (self.api.clone(), entry.id.clone());
        self.ask_team(async move {
            match api.use_template(&id, &given).await {
                Ok(made) => Got::Made(id, made),
                Err(e) => Got::Failed(t!("teams_make_failed", error = format!("{e:#}"))),
            }
        });
    }

    fn write_team(&mut self) {
        let d = &self.discover.teams;
        let Some(n) = d.new.as_ref().filter(|n| !d.busy && ready(n)) else { return };
        let given = ExportTemplate { name: n.name.text.trim().to_owned(), description: n.about.text.trim().to_owned(), bots: n.bots.clone(), routines: n.routines, tasks: n.tasks };
        let api = self.api.clone();
        self.ask_team(async move {
            let kept = async {
                let out = api.export_template(&given).await?;
                anyhow::Ok(Got::Kept(api.keep_template(&serde_json::to_value(&out.template)?).await?, out.left))
            };
            kept.await.unwrap_or_else(|e| Got::Failed(t!("teams_new_failed", error = format!("{e:#}"))))
        });
    }

    fn pick_team_file(&mut self, tx: &mut Tx) {
        let options = rune::FileDialogOptions::new().filter(t!("teams_file_kind"), &["json"]);
        tx.open_file(options, |s: &mut Host, picked: rune::FileDialogResult, tx: &mut Tx| {
            if let Ok(Some(path)) = picked {
                s.read_team_file(path);
            }
            s.rebuild();
            tx.instant();
        });
    }

    fn read_team_file(&mut self, path: PathBuf) {
        let api = self.api.clone();
        self.ask_team(async move {
            let kept = async {
                let words = tokio::fs::read_to_string(&path).await?;
                let file = serde_json::from_str(&words).map_err(|_| anyhow::anyhow!(t!("teams_not_json")))?;
                api.keep_template(&file).await
            };
            match kept.await {
                Ok(entry) => Got::Kept(entry, vec![]),
                Err(e) => Got::Failed(t!("teams_file_failed", error = format!("{e:#}"))),
            }
        });
    }

    fn save_team(&self, template: &TeamTemplate) {
        let (file, template) = (format!("{}.json", template.name.replace(['/', ':', '\\'], "-")), template.clone());
        self.act(async move {
            let at = crate::cards::file_place("", &file, true).ok_or_else(|| anyhow::anyhow!(t!("slash_no_downloads")))?;
            std::fs::write(&at, serde_json::to_vec_pretty(&template)?)?;
            crate::system_open::reveal(&at)?;
            Ok(crate::panels::Loaded::Said(t!("teams_saved").into()))
        });
    }

    fn forget_team(&mut self, id: String) {
        let api = self.api.clone();
        self.ask_team(async move {
            match api.forget_template(&id).await {
                Ok(()) => Got::Gone(id),
                Err(e) => Got::Failed(t!("ui_failed", error = format!("{e:#}"))),
            }
        });
    }

    fn read_whole(&mut self, part: &str) {
        let whole = &mut self.discover.teams.whole;
        if whole.iter().any(|w| w == part) { whole.retain(|w| w != part) } else { whole.push(part.to_owned()) }
    }
}

fn ready(n: &New) -> bool {
    !n.name.text.trim().is_empty() && !n.bots.is_empty()
}

fn face(a: &TemplateAgent, size: f32) -> El {
    shell::avatar(&face_of(&a.key, a.avatar.as_deref(), a.color.as_deref()), size)
}

/// `<<key>>` in a team's words as the person has answered it so far, else as the question's own words.
fn told(d: &Teams, t: &TeamTemplate, words: &str) -> String {
    t.params.iter().enumerate().fold(words.to_owned(), |out, (i, p)| {
        let given = d.answers.get(i).map(|a| a.text.trim()).filter(|a| !a.is_empty());
        out.replace(&format!("<<{}>>", p.key), given.unwrap_or(&format!("[{}]", p.label)))
    })
}

fn brings(t: &TeamTemplate) -> String {
    let mut parts = vec![plural!("teams_bots", t.agents.len())];
    if !t.tasks.is_empty() {
        parts.push(plural!("teams_tasks", t.tasks.len()));
    }
    if !t.routines.is_empty() {
        parts.push(plural!("teams_routines", t.routines.len()));
    }
    parts.join(" · ")
}

/// The teams among the ready-made bots, the person's own first; none from a server without them.
pub(crate) fn list(s: &Host, p: &Pal) -> Option<El> {
    let d = &s.discover.teams;
    let list = d.list.as_ref()?;
    let cards = list.iter().map(|t| team_card(p, t)).collect();
    let ways = row()
        .key("teams-ways")
        .w_full()
        .gap(8.0)
        .center_y()
        .child(text(t!("teams_sub")).color(p.muted).grow(1.0).min_w(0.0).wrap())
        .child(button(p, "teams-open-file", t!("teams_open_file"), Variant::Ghost, None, !d.busy).on_press(|s: &mut Host, tx: &mut Tx| s.pick_team_file(tx)))
        .child(button(p, "teams-from-mine", t!("teams_from_mine"), Variant::Ghost, None, !own_bots(s).is_empty()).on_press(|s: &mut Host| s.new_team()));
    let body = col().key("teams-body").w_full().gap(14.0).child(ways).children(problem(p, d)).child(grid("teams-grid", 2, 16.0, cards));
    Some(section(p, "teams", t!("teams_title"), None, body))
}

fn problem(p: &Pal, d: &Teams) -> Option<El> {
    d.problem.as_ref().map(|why| crate::botpage::note(p, "teams-problem", why))
}

fn team_card(p: &Pal, entry: &TemplateEntry) -> El {
    let t = &entry.template;
    let id = entry.id.clone();
    col()
        .key(format!("team-{}", entry.id))
        .role("button")
        .label(t.name.clone())
        .w_full()
        .h(188.0)
        .px(20.0)
        .py(18.0)
        .gap(10.0)
        .radius(18.0)
        .border(1.0, p.border_muted)
        .hover(p.layer1)
        .child(row().key("team-faces").w_full().gap(6.0).center_y().children(t.agents.iter().take(6).map(|a| face(a, 36.0))))
        .child(text(t.name.clone()).font(TextStyle::new(17.0, 600.0)).color(p.text).truncate())
        .child(text(t.description.clone()).color(p.muted).max_lines(2).wrap())
        .child(rune::spacer())
        .child(text(if entry.own { format!("{} · {}", t!("teams_own"), brings(t)) } else { brings(t) }).font(type_::LABEL).color(p.faint).truncate())
        .on_press(move |s: &mut Host| s.open_team(&id))
}

/// Which of these pages is open, so each is scrolled by itself and opens at its top.
pub(crate) fn place(s: &Host) -> String {
    let d = &s.discover.teams;
    match (&d.open, &d.new) {
        _ if s.discover.part != crate::discover::Part::Bots => String::new(),
        (Some(id), _) if d.made.is_some() => format!("-made-{id}"),
        (Some(id), _) => format!("-team-{id}"),
        (_, Some(_)) => "-new".into(),
        _ => String::new(),
    }
}

/// The open team's page, or the page that writes one.
pub(crate) fn page(s: &Host, p: &Pal, c: &Catalog) -> Option<Vec<El>> {
    let d = &s.discover.teams;
    if let Some(n) = &d.new {
        return Some(new_page(s, p, n));
    }
    let entry = d.list.iter().flatten().find(|t| Some(&t.id) == d.open.as_ref())?;
    let t = &entry.template;
    if let Some(made) = &d.made {
        return Some(made_page(p, d, t, made));
    }
    let mut out = vec![back(p, "team-back", t!("teams_back"), Host::close_team), heading(p, &t.name, &t.description, tools(p, entry, d.busy))];
    out.extend(problem(p, d));
    if !d.left.is_empty() {
        out.push(lines(p, "team-left", t!("teams_left"), &d.left));
    }
    if !t.params.is_empty() {
        let asked = t.params.iter().enumerate().map(|(i, q)| question(p, d, i, &q.label)).collect();
        out.push(part(p, "team-asks", t!("teams_asks"), None, asked));
    }
    let busy = d.busy;
    out.push(row().key("team-make-row").child(button(p, "team-make", if busy { t!("teams_making") } else { t!("teams_make") }, Variant::Submit, None, !busy).on_press(Host::make_team)));
    out.push(part(p, "team-bots", t!("teams_part_bots"), Some(t!("teams_part_bots_hint")), t.agents.iter().map(|a| bot_row(p, d, c, t, a)).collect()));
    if !t.tasks.is_empty() {
        out.push(part(p, "team-tasks", t!("teams_part_tasks"), Some(t!("teams_part_tasks_hint")), t.tasks.iter().map(|x| task_row(p, d, t, x)).collect()));
    }
    if !t.routines.is_empty() {
        out.push(part(p, "team-routines", t!("teams_part_routines"), Some(t!("teams_part_routines_hint")), t.routines.iter().map(|r| routine_row(s, p, d, t, r)).collect()));
    }
    if !t.connections.is_empty() {
        let known = s.settings.connect.list.as_ref().map(|l| l.catalog.as_slice()).unwrap_or_default();
        let apps = t
            .connections
            .iter()
            .map(|id| {
                let name = known.iter().find(|e| &e.id == id).map_or_else(|| id.clone(), |e| e.name.clone());
                item(p, &format!("team-app-{id}"), Some(crate::discover_apps::logo(p, Some(id), &name, 32.0)), name, None, vec![])
            })
            .collect();
        out.push(part(p, "team-apps", t!("teams_part_apps"), Some(t!("teams_part_apps_hint")), apps));
    }
    Some(out)
}

fn part(p: &Pal, key: &str, title: &str, hint: Option<&str>, rows: Vec<El>) -> El {
    card(p, key, Some(title), hint.map(str::to_owned), rows)
}

fn lines(p: &Pal, key: &str, title: &str, list: &[String]) -> El {
    part(p, key, title, None, list.iter().enumerate().map(|(i, l)| item(p, &format!("{key}-{i}"), None, l.clone(), None, vec![])).collect())
}

fn tools(p: &Pal, entry: &TemplateEntry, busy: bool) -> Vec<El> {
    if !entry.own {
        return vec![];
    }
    let (template, id) = (entry.template.clone(), entry.id.clone());
    vec![
        button(p, "team-save", t!("teams_save"), Variant::Neutral, None, true).on_press(move |s: &mut Host| s.save_team(&template)),
        button(p, "team-delete", t!("teams_delete"), Variant::GhostMuted, None, !busy).on_press(move |s: &mut Host| s.forget_team(id.clone())),
    ]
}

fn question(p: &Pal, d: &Teams, i: usize, label: &str) -> El {
    let empty = TextEdit::default();
    let value = d.answers.get(i).unwrap_or(&empty);
    let field = text_input(value, type_::BODY).key(format!("team-ask-{i}-input")).label(label.to_owned()).single_line().color(p.text).on_edit(move |s: &mut Host| {
        let d = &mut s.discover.teams;
        d.answers.get_mut(i).unwrap_or(&mut d.stray)
    });
    col()
        .key(format!("team-ask-{i}"))
        .w_full()
        .px(16.0)
        .py(12.0)
        .gap(8.0)
        .child(text(label.to_owned()).color(p.text).wrap())
        .child(el().key("team-ask-box").w_full().px(12.0).py(9.0).radius(12.0).fill(p.bg_base).border(1.0, p.border).child(field.grow(1.0)))
}

/// A part of the team that opens to all it says.
fn opens(p: &Pal, d: &Teams, key: String, lead: Option<El>, name: String, hint: String, whole: Vec<String>) -> El {
    let open = d.whole.contains(&key);
    let chevron = rune::icon(if open { &shell::CHEVRON_DOWN } else { &shell::CHEVRON_RIGHT }, 16.0).color(p.muted);
    let head = item(p, &format!("{key}-head"), lead, name.clone(), Some(hint).filter(|h| !h.is_empty()), vec![chevron]);
    let pressed = key.clone();
    let mut out = col().key(key).w_full().child(head.role("button").label(name).radius(16.0).hover(p.layer2).on_press(move |s: &mut Host| s.read_whole(&pressed)));
    if open {
        let words = whole.into_iter().filter(|w| !w.trim().is_empty()).enumerate();
        out = out.child(col().key("whole").w_full().px(16.0).pb(16.0).gap(12.0).children(words.map(|(i, w)| text(w).key(format!("whole-{i}")).color(p.muted).selectable(true).wrap())));
    }
    out
}

fn name_of(t: &TeamTemplate, key: &str) -> String {
    t.agents.iter().find(|a| a.key == key).map_or_else(|| key.to_owned(), |a| a.name.clone())
}

/// A rule in the person's words: the command alone, without the tool it is written for and the mark that any words
/// may follow.
pub(crate) fn rules(list: &[String]) -> String {
    list.iter().map(|r| r.strip_prefix("Bash(").and_then(|r| r.strip_suffix(')')).map_or(r.as_str(), |r| r.trim_end_matches(" *"))).collect::<Vec<_>>().join(", ")
}

/// What holds the bot back and whom it gives work to, a line each.
fn holds(t: &TeamTemplate, a: &TemplateAgent) -> Vec<String> {
    let g = &a.gates;
    let mut out = vec![];
    match g.approval.as_deref() {
        Some("ask") => out.push(t!("teams_gate_ask").to_owned()),
        Some("auto") => out.push(t!("teams_gate_auto").to_owned()),
        Some("plan") => out.push(t!("teams_gate_plan").to_owned()),
        _ => {}
    }
    if g.reviewer.as_deref().is_some_and(|r| !r.is_empty()) {
        out.push(t!("teams_gate_reviewer").to_owned());
    }
    if !g.ask.is_empty() {
        out.push(t!("teams_gate_rules", rules = rules(&g.ask)));
    }
    if !g.block.is_empty() {
        out.push(t!("teams_gate_block", rules = rules(&g.block)));
    }
    if !g.second_yes.is_empty() {
        out.push(t!("teams_gate_second", rules = rules(&g.second_yes)));
    }
    let h = &a.handover;
    let to = h.to.iter().filter_map(|x| x.agent.as_deref().map(|k| name_of(t, k)).or_else(|| x.label.clone())).collect::<Vec<_>>().join(", ");
    if !to.is_empty() {
        out.push(if h.limited { t!("teams_gives_only", bots = to) } else { t!("teams_gives", bots = to) });
    }
    if let Some(key) = &h.escalate_to {
        out.push(t!("teams_escalates", bot = name_of(t, key)));
    }
    out
}

fn bot_row(p: &Pal, d: &Teams, c: &Catalog, t: &TeamTemplate, a: &TemplateAgent) -> El {
    let holds = holds(t, a);
    let mut whole = vec![told(d, t, &a.instructions)];
    let mut also = vec![];
    if a.browser {
        also.push(t!("teams_browser").to_owned());
    }
    if let Some(engine) = &a.engine {
        also.push(t!("teams_runs_on", engine = [Some(engine), a.model.as_ref()].into_iter().flatten().cloned().collect::<Vec<_>>().join(" · ")));
    }
    let skills: Vec<String> =
        a.skills.iter().map(|n| c.skills.iter().find(|k| &k.name == n).map_or_else(|| n.clone(), |k| k.title.clone())).chain(a.new_skills.iter().map(|k| k.name.clone())).collect();
    if !skills.is_empty() {
        also.push(t!("teams_skills", skills = skills.join(", ")));
    }
    whole.push(also.join("\n"));
    whole.extend(a.new_skills.iter().map(|k| format!("{}: {}\n\n{}", k.name, k.description, k.body)));
    let hint = std::iter::once(told(d, t, &a.description)).chain(holds).filter(|l| !l.is_empty()).collect::<Vec<_>>().join("\n");
    opens(p, d, format!("bot:{}", a.key), Some(face(a, 40.0)), a.name.clone(), hint, whole)
}

fn task_row(p: &Pal, d: &Teams, t: &TeamTemplate, x: &TemplateTask) -> El {
    let title = |key: &String| t.tasks.iter().find(|o| &o.key == key).map(|o| format!("“{}”", told(d, t, &o.title)));
    let mut hint = vec![x.agent.as_deref().map_or_else(|| t!("teams_nobody").to_owned(), |a| name_of(t, a))];
    let needs = x.needs.iter().filter_map(title).collect::<Vec<_>>().join(", ");
    if !needs.is_empty() {
        hint.push(t!("teams_after", tasks = needs));
    }
    let mut whole = vec![told(d, t, &x.description)];
    whole.extend(x.parent.as_ref().and_then(title).map(|task| t!("teams_part_of", task = task)));
    opens(p, d, format!("task:{}", x.key), None, told(d, t, &x.title), hint.join(" · "), whole)
}

fn routine_row(s: &Host, p: &Pal, d: &Teams, t: &TeamTemplate, r: &TemplateRoutine) -> El {
    let hint = format!("{} · {}", name_of(t, &r.agent), schedule_words(&r.schedule));
    let mut whole = vec![told(d, t, &r.prompt)];
    whole.extend(r.steps.iter().map(|step| {
        // The bot a step asks is one of the team, which has no bot of its own here yet.
        let kind = match &step.bot {
            Some(key) => t!("routine_flow_bot_step_named", name = name_of(t, key)),
            None => crate::routine_flow::step_title(s, step),
        };
        format!("{kind}: {}", told(d, t, &crate::routine_flow::step_summary(step)))
    }));
    whole.extend([&r.settings.watch_url, &r.settings.check_url, &r.settings.check_file].into_iter().flatten().map(|at| told(d, t, at)));
    opens(p, d, format!("routine:{}", r.key), None, told(d, t, &r.name), hint, whole)
}

fn made_page(p: &Pal, d: &Teams, t: &TeamTemplate, made: &TemplateMade) -> Vec<El> {
    let mut out = vec![heading(p, &t!("teams_made", name = told(d, t, &t.name)), "", vec![button(p, "team-done", t!("teams_done"), Variant::Neutral, None, true).on_press(Host::close_team)])];
    let bots = made
        .bots
        .iter()
        .map(|b| {
            let id = b.id.clone();
            let open = button(p, &format!("team-open-{}", b.id), t!("teams_made_open"), Variant::Neutral, None, true).on_press(move |s: &mut Host| s.open_bot_chat(&id));
            item(p, &format!("team-made-{}", b.id), Some(shell::avatar(b, 40.0)), b.name.clone(), b.description.clone(), vec![open])
        })
        .collect();
    out.push(part(p, "team-made-bots", t!("teams_part_bots"), None, bots));
    if !made.tasks.is_empty() {
        let board = button(p, "team-board", t!("teams_made_board"), Variant::Neutral, None, true).on_press(|s: &mut Host| s.open_tool(crate::today::Tool::Tasks));
        let next = item(p, "team-made-next", None, plural!("teams_tasks", made.tasks.len()), Some(t!("teams_made_tasks").into()), vec![board]);
        out.push(part(p, "team-made-tasks", t!("teams_part_tasks"), None, vec![next]));
    }
    if !made.routines.is_empty() {
        out.push(faint(p, t!("teams_made_routines")));
    }
    if !made.notes.is_empty() {
        out.push(lines(p, "team-made-notes", t!("teams_made_notes"), &made.notes));
    }
    out
}

fn new_page(s: &Host, p: &Pal, n: &New) -> Vec<El> {
    let d = &s.discover.teams;
    let bots = own_bots(s)
        .into_iter()
        .map(|b| {
            let (id, on) = (b.id.clone(), n.bots.contains(&b.id));
            let toggle = switch(p, &format!("team-new-bot-{}", b.id), &b.name, on, move |n| if on { n.bots.retain(|x| *x != id) } else { n.bots.push(id.clone()) });
            item(p, &format!("team-new-{}", b.id), Some(shell::avatar(b, 36.0)), b.name.clone(), b.description.clone().filter(|d| !d.is_empty()), vec![toggle])
        })
        .collect();
    let with = vec![
        item(p, "team-new-routines-row", None, t!("teams_new_routines"), Some(t!("teams_new_routines_hint").into()), vec![switch(p, "team-new-routines", t!("teams_new_routines"), n.routines, |n| n.routines = !n.routines)]),
        item(p, "team-new-tasks-row", None, t!("teams_new_tasks"), Some(t!("teams_new_tasks_hint").into()), vec![switch(p, "team-new-tasks", t!("teams_new_tasks"), n.tasks, |n| n.tasks = !n.tasks)]),
    ];
    let mut out = vec![back(p, "team-back", t!("teams_back"), Host::close_team), heading(p, t!("teams_new_title"), t!("teams_new_sub"), vec![])];
    out.push(labelled(p, "team-new-name-field", t!("teams_new_name"), None).child(input(p, "team-new-name", t!("teams_new_name"), t!("teams_new_name_hint"), &n.name, false, |s| edit(s, |n| &mut n.name))));
    out.push(labelled(p, "team-new-about-field", t!("teams_new_about"), None).child(input(p, "team-new-about", t!("teams_new_about"), t!("teams_new_about_hint"), &n.about, false, |s| edit(s, |n| &mut n.about))));
    out.push(part(p, "team-new-bots", t!("teams_new_bots"), None, bots));
    out.push(card(p, "team-new-with", None, None, with));
    out.extend(problem(p, d));
    out.push(row().key("team-new-make-row").child(
        button(p, "team-new-make", if d.busy { t!("teams_making") } else { t!("teams_new_make") }, Variant::Submit, None, !d.busy && ready(n)).on_press(Host::write_team),
    ));
    out
}

fn edit(s: &mut Host, of: fn(&mut New) -> &mut TextEdit) -> &mut TextEdit {
    of(s.discover.teams.new.get_or_insert_default())
}

fn switch(p: &Pal, key: &str, label: &str, on: bool, change: impl Fn(&mut New) + 'static) -> El {
    row().key(format!("{key}-toggle")).role("switch").label(label.to_owned()).child(shell::switch(p, key, on)).on_press(move |s: &mut Host| {
        if let Some(n) = &mut s.discover.teams.new {
            change(n);
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_question_not_answered_yet_shows_as_itself_in_the_words() {
        let t = TeamTemplate { params: vec![protocol::TemplateParam { key: "project".into(), label: "Project".into(), ..Default::default() }], ..Default::default() };
        let mut d = Teams { answers: vec![TextEdit::default()], ..Default::default() };
        assert_eq!(told(&d, &t, "Plan <<project>> {{x}}"), "Plan [Project] {{x}}");
        d.answers = vec![TextEdit::new("Blue ")];
        assert_eq!(told(&d, &t, "Plan <<project>>"), "Plan Blue");
        assert_eq!(rules(&["Bash(git push *)".into(), "Edit".into()]), "git push, Edit");
    }
}
