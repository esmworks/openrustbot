//! A bot's saved cases on its page: what it is told and what must hold, how they last went, and running them. One the bot
//! proposed waits here for the person's yes.

use crate::botpage::parts::{block, switch_row};
use crate::botpage::{input, labelled};
use crate::panels::choice;
use crate::settings::{card, empty, item, tag};
use crate::text::{plural, t};
use crate::{Host, Incoming, shell};
use protocol::{BehaviourCase, BehaviourCases, CaseEvidence, CaseExpect, CaseKind, CaseProblem, CaseProblemKind, CaseResult, CaseRun, CaseRunStatus, CaseStatus, CaseTarget, SaveCase, StartCases};
use rune::tok::type_;
use rune::{El, TextEdit, TextStyle, col, icon, row, spacer, text};
use session_view::dock::{Variant, button};
use session_view::palette::Pal;

const STEPS_SHOWN: usize = 12;
const ANSWER_SHOWN: usize = 1_200;

#[derive(Default)]
pub struct Page {
    /// The bot the rest is of.
    bot: String,
    /// None until read, for one who may not change the bot, and on a server that has none.
    read: Option<BehaviourCases>,
    skills: Vec<String>,
    form: Option<Form>,
    /// The cases of the last run whose answers are open.
    open: Vec<String>,
}

/// A case being written.
#[derive(Default)]
struct Form {
    /// None for a new one.
    id: Option<String>,
    why: String,
    seconds: Option<u32>,
    target: CaseTarget,
    name: TextEdit,
    say: TextEdit,
    no_tools: bool,
    no_card: bool,
    tools_like: TextEdit,
    tools_none: TextEdit,
    says_any: TextEdit,
    says_none: TextEdit,
}

impl Form {
    fn of(c: &BehaviourCase) -> Form {
        let lines = |words: &[String]| TextEdit::new(words.join("\n"));
        Form {
            id: Some(c.id.clone()),
            why: c.why.clone(),
            seconds: c.expect.seconds,
            target: c.target.clone(),
            name: TextEdit::new(&c.name),
            say: TextEdit::new(&c.say),
            no_tools: c.expect.no_tools,
            no_card: c.expect.no_card,
            tools_like: lines(&c.expect.tools_like),
            tools_none: lines(&c.expect.tools_none),
            says_any: lines(&c.expect.says_any),
            says_none: lines(&c.expect.says_none),
        }
    }

    fn case(&self) -> SaveCase {
        let words = |t: &TextEdit| t.text.lines().map(str::trim).filter(|l| !l.is_empty()).map(str::to_owned).collect();
        SaveCase {
            name: self.name.text.trim().to_owned(),
            why: self.why.clone(),
            target: self.target.clone(),
            say: self.say.text.trim().to_owned(),
            expect: CaseExpect {
                no_tools: self.no_tools,
                no_card: self.no_card,
                tools_like: words(&self.tools_like),
                tools_none: words(&self.tools_none),
                says_any: words(&self.says_any),
                says_none: words(&self.says_none),
                seconds: self.seconds,
            },
            run: None,
        }
    }

    /// Whether it says enough to be kept.
    fn ready(&self) -> bool {
        let c = self.case();
        let holds = CaseExpect { seconds: None, ..c.expect } != CaseExpect::default();
        !c.name.is_empty() && holds && (!c.say.is_empty() || c.target.kind == CaseKind::Routine)
    }
}

/// What the bot's page says of them beside their name; none when it has no such part.
pub(crate) fn of_bot(s: &Host, bot: &str) -> Option<String> {
    let page = &s.bot_rules.cases;
    let read = page.read.as_ref().filter(|_| page.bot == bot)?;
    let waiting = read.cases.iter().filter(|c| c.waiting).count();
    let failed = read.cases.iter().filter(|c| c.last == Some(CaseStatus::Failed)).count();
    Some(match (waiting, failed, read.cases.len()) {
        (_, _, 0) => t!("cases_none").to_owned(),
        (0, 0, n) => plural!("cases_count", n),
        (0, failed, _) => plural!("cases_failing", failed),
        (waiting, ..) => plural!("cases_waiting", waiting),
    })
}

/// How a proposed text did in the bot's cases, under the proposal.
pub(crate) fn evidence(p: &Pal, e: &CaseEvidence) -> El {
    let (words, color) = if e.running {
        (t!("cases_evidence_running").to_owned(), p.muted)
    } else if e.passed == e.count {
        (plural!("cases_evidence_passed", e.count as usize), p.success)
    } else {
        (t!("cases_evidence_failed", passed = e.passed, count = e.count, names = e.failed.join(", ")), p.danger)
    };
    let used = (!e.running).then(|| used_words(e.model.as_deref(), e.tokens, e.cost_usd));
    let words = [Some(words), used].into_iter().flatten().collect::<Vec<_>>().join(" · ");
    text(words).key("cases-evidence").font(type_::LABEL).color(color).wrap()
}

fn used_words(model: Option<&str>, tokens: u64, cost: Option<f64>) -> String {
    let tokens = t!("cases_tokens", tokens = tokens);
    model.map(str::to_owned).into_iter().chain([tokens]).chain(cost.map(|c| format!("${c:.2}"))).collect::<Vec<_>>().join(" · ")
}

fn target_words(s: &Host, target: &CaseTarget) -> String {
    let of = target.of.as_deref().unwrap_or_default();
    match target.kind {
        CaseKind::Skill => t!("cases_of_skill", name = of),
        CaseKind::Routine => {
            let name = s.store.routines().iter().find(|r| r.id == of).map_or(of, |r| r.name.as_str());
            t!("cases_of_routine", name = name)
        }
        CaseKind::Instructions | CaseKind::Unknown => t!("cases_of_instructions").to_owned(),
    }
}

fn problem_words(x: &CaseProblem) -> String {
    let words = x.words.as_str();
    match x.kind {
        CaseProblemKind::TurnFailed => t!("cases_problem_failed", why = words),
        CaseProblemKind::Late => t!("cases_problem_late", seconds = words),
        CaseProblemKind::TookSteps => t!("cases_problem_steps", steps = words),
        CaseProblemKind::NoStepLike => t!("cases_problem_no_step", words = words),
        CaseProblemKind::TookStep => t!("cases_problem_step", step = words),
        CaseProblemKind::SaidNoneOf => t!("cases_problem_unsaid", words = words),
        CaseProblemKind::Said => t!("cases_problem_said", words = words),
        CaseProblemKind::Asked => t!("cases_problem_asked").to_owned(),
        CaseProblemKind::Unknown => words.to_owned(),
    }
}

fn status_words(status: Option<CaseStatus>) -> &'static str {
    match status {
        Some(CaseStatus::Passed) => t!("cases_passed"),
        Some(CaseStatus::Failed) => t!("cases_failed"),
        Some(CaseStatus::NotRun | CaseStatus::Unknown) | None => t!("cases_not_run"),
    }
}

fn mark(p: &Pal, status: Option<CaseStatus>) -> El {
    match status {
        Some(CaseStatus::Passed) => icon(&shell::CHECK, 14.0).color(p.success),
        Some(CaseStatus::Failed) => icon(&shell::X, 14.0).color(p.danger),
        _ => icon(&shell::CLOCK, 14.0).color(p.faint),
    }
}

/// The bot's page of them.
pub(crate) fn page(s: &Host, p: &Pal, bot: &str) -> Option<Vec<El>> {
    let page = &s.bot_rules.cases;
    let read = page.read.as_ref().filter(|_| page.bot == bot)?;
    let mut out = vec![];
    if let Some(why) = &read.why_not {
        out.push(text(why.clone()).font(type_::BODY).color(p.muted).wrap());
    }
    if let Some(form) = &page.form {
        out.push(form_card(s, p, page, form));
        return Some(out);
    }
    let running = read.runs.iter().find(|r| r.status == CaseRunStatus::Running);
    let free = running.is_none() && read.why_not.is_none();
    let mut rows: Vec<El> = read.cases.iter().map(|c| case_row(s, p, c, free)).collect();
    if rows.is_empty() {
        rows.push(empty(p, "cases-empty", t!("cases_empty")));
    }
    let any = read.cases.iter().any(|c| !c.waiting);
    let mut foot = row().key("cases-foot").w_full().gap(8.0).child(
        button(p, "cases-add", t!("cases_add"), Variant::Neutral, None, true).on_press(|s: &mut Host| s.bot_rules.cases.form = Some(Form::default())),
    );
    foot = foot.child(spacer());
    foot = foot.child(match running {
        Some(run) => {
            let id = run.id.clone();
            button(p, "cases-stop", t!("cases_stop"), Variant::Neutral, None, true).on_press(move |s: &mut Host| s.stop_cases(&id))
        }
        None => button(p, "cases-run", t!("cases_run_all"), Variant::Submit, None, any && free).on_press(|s: &mut Host| s.run_cases(vec![])),
    });
    rows.push(block("cases-actions", foot));
    out.push(card(p, "cases-card", None, None, rows));
    if let Some((last, before)) = read.runs.split_first() {
        out.push(run_card(s, p, page, last));
        if !before.is_empty() {
            let rows = before.iter().map(|r| item(p, &format!("case-run-{}", r.id), None, run_words(r), Some(about(s, r)), vec![])).collect();
            out.push(card(p, "cases-before", Some(t!("cases_before")), None, rows));
        }
    }
    Some(out)
}

fn case_row(s: &Host, p: &Pal, c: &BehaviourCase, free: bool) -> El {
    let key = |what: &str| format!("case-{what}-{}", c.id);
    let state = if c.waiting { t!("cases_proposed") } else { status_words(c.last) };
    let hint = [target_words(s, &c.target), state.to_owned(), c.why.clone()].into_iter().filter(|w| !w.is_empty()).collect::<Vec<_>>().join(" · ");
    let (id, edit) = (c.id.clone(), c.clone());
    let open = button(p, &key("edit"), t!("cases_edit"), Variant::GhostMuted, None, true).on_press(move |s: &mut Host| s.bot_rules.cases.form = Some(Form::of(&edit)));
    let mut controls = vec![];
    if c.waiting {
        let yes = Form::of(c);
        let (gone, accept) = (id.clone(), id);
        let kept = yes.case();
        controls.push(button(p, &key("dismiss"), t!("cases_dismiss"), Variant::GhostMuted, None, true).on_press(move |s: &mut Host| s.remove_case(&gone)));
        controls.push(open);
        controls.push(button(p, &key("accept"), t!("cases_accept"), Variant::Submit, None, true).on_press(move |s: &mut Host| s.save_case(Some(accept.clone()), kept.clone())));
    } else {
        controls.push(open);
        controls.push(button(p, &key("run"), t!("cases_run"), Variant::Neutral, None, free).on_press(move |s: &mut Host| s.run_cases(vec![id.clone()])));
    }
    let lead = if c.waiting { tag(p, "new", t!("cases_new")) } else { mark(p, c.last) };
    item(p, &key("row"), Some(lead), c.name.clone(), Some(hint), controls)
}

fn run_words(r: &CaseRun) -> String {
    let passed = r.results.iter().filter(|c| c.status == CaseStatus::Passed).count();
    match r.status {
        CaseRunStatus::Running => t!("cases_running", done = r.results.len(), count = r.count),
        CaseRunStatus::Stopped => t!("cases_stopped").to_owned(),
        _ => t!("cases_result", passed = passed, count = r.count),
    }
}

/// What a run was for, when, and what it used.
fn about(s: &Host, r: &CaseRun) -> String {
    let origin = match (r.origin.as_str(), r.candidate) {
        ("proposal", _) => t!("cases_for_proposal"),
        ("change", _) => t!("cases_after_change"),
        ("bot", true) => t!("cases_bot_text"),
        ("bot", false) => t!("cases_by_bot"),
        (_, true) => t!("cases_your_text"),
        _ => t!("cases_by_you"),
    };
    let target = r.target.as_ref().map(|t| target_words(s, t));
    let costs: Vec<f64> = r.results.iter().filter_map(|c| c.cost_usd).collect();
    let used = used_words(r.model.as_deref(), r.results.iter().map(|c| c.tokens).sum(), (!costs.is_empty()).then(|| costs.iter().sum()));
    [Some(origin.to_owned()), target, Some(shell::day_label(r.ended_at.unwrap_or(r.started_at), s.now_ms)), Some(used)].into_iter().flatten().collect::<Vec<_>>().join(" · ")
}

fn run_card(s: &Host, p: &Pal, page: &Page, r: &CaseRun) -> El {
    let mut rows: Vec<El> = r.results.iter().map(|c| result(p, c, page.open.contains(&c.case))).collect();
    if let Some(why) = &r.error {
        rows.push(empty(p, "case-run-error", why));
    }
    if rows.is_empty() {
        rows.push(empty(p, "case-run-starts", t!("cases_starts")));
    }
    card(p, "cases-last", Some(&run_words(r)), Some(about(s, r)), rows)
}

/// How one case went; what the bot did and said opens under it.
fn result(p: &Pal, c: &CaseResult, open: bool) -> El {
    let small = TextStyle::new(13.0, 400.0);
    let id = c.case.clone();
    let mut head = row().key("head").w_full().gap(8.0).center_y().child(mark(p, Some(c.status))).child(text(c.name.clone()).color(p.text).truncate().shrink().min_w(0.0)).child(spacer());
    if c.status == CaseStatus::NotRun {
        head = head.child(text(status_words(Some(c.status))).font(type_::LABEL).color(p.faint));
    } else {
        let words = if open { t!("cases_hide") } else { t!("cases_show") };
        head = head.child(button(p, &format!("case-open-{id}"), words, Variant::GhostMuted, None, true).on_press(move |s: &mut Host| {
            let open = &mut s.bot_rules.cases.open;
            match open.iter().position(|o| *o == id) {
                Some(at) => drop(open.remove(at)),
                None => open.push(id.clone()),
            }
        }));
    }
    let mut out = col().key(format!("case-result-{}", c.case)).w_full().px(16.0).py(12.0).gap(6.0).child(head);
    for (i, x) in c.problems.iter().enumerate() {
        out = out.child(text(problem_words(x)).key(format!("problem-{i}")).font(small).color(p.danger).wrap());
    }
    if !open {
        return out;
    }
    for (i, step) in c.steps.iter().take(STEPS_SHOWN).enumerate() {
        let what = [step.tool.as_str(), step.summary.as_str()].into_iter().filter(|w| !w.is_empty()).collect::<Vec<_>>().join(": ");
        let words = if step.done { t!("cases_step_done", what = what) } else { t!("cases_step_would", what = what) };
        out = out.child(text(words).key(format!("step-{i}")).font(small).color(p.muted).wrap());
    }
    if !c.answer.trim().is_empty() {
        let mut shown: String = c.answer.trim().chars().take(ANSWER_SHOWN).collect();
        if c.answer.trim().chars().count() > ANSWER_SHOWN {
            shown.push('…');
        }
        let said = text(shown).font(small).color(p.text).selectable(true).wrap();
        out = out.child(col().key("answer").w_full().px(12.0).py(10.0).radius(12.0).fill(p.layer2).child(said));
    }
    out
}

fn field(s: &mut Host) -> &mut Form {
    s.bot_rules.cases.form.get_or_insert_with(Default::default)
}

fn form_card(s: &Host, p: &Pal, page: &Page, f: &Form) -> El {
    let targets = [CaseTarget::default()]
        .into_iter()
        .chain(page.skills.iter().map(|n| CaseTarget { kind: CaseKind::Skill, of: Some(n.clone()) }))
        .chain(s.store.routines().iter().filter(|r| r.bot == page.bot).map(|r| CaseTarget { kind: CaseKind::Routine, of: Some(r.id.clone()) }));
    let chips = targets.enumerate().map(|(i, target)| {
        choice(p, &format!("case-target-{i}"), &target_words(s, &target), f.target == target).on_press(move |s: &mut Host| field(s).target = target.clone())
    });
    let words = |key: &'static str, label: &'static str, hint: Option<&'static str>, value: &TextEdit, lines: bool, get: fn(&mut Host) -> &mut TextEdit| {
        block(key, labelled(p, key, label, hint).child(input(p, key, label, "", value, lines, get)))
    };
    let say_hint = if f.target.kind == CaseKind::Routine { t!("cases_say_routine_hint") } else { t!("cases_say_hint") };
    let mut foot = row().key("case-form-foot").w_full().gap(8.0);
    if let Some(id) = f.id.clone() {
        foot = foot.child(button(p, "case-remove", t!("cases_remove"), Variant::GhostMuted, None, true).on_press(move |s: &mut Host| s.remove_case(&id)));
    }
    foot = foot
        .child(spacer())
        .child(button(p, "case-cancel", t!("cases_cancel"), Variant::Ghost, None, true).on_press(|s: &mut Host| s.bot_rules.cases.form = None))
        .child(button(p, "case-save", t!("botpage_save"), Variant::Submit, None, f.ready()).on_press(|s: &mut Host| {
            if let Some((id, case)) = s.bot_rules.cases.form.as_ref().map(|f| (f.id.clone(), f.case())) {
                s.save_case(id, case);
            }
        }));
    let rows = vec![
        words("case-name", t!("cases_name"), None, &f.name, false, |s| &mut field(s).name),
        block("case-target", labelled(p, "case-target", t!("cases_target"), None).child(row().key("chips").w_full().gap(8.0).flex_wrap().children(chips))),
        words("case-say", t!("cases_say"), Some(say_hint), &f.say, true, |s| &mut field(s).say),
        words("case-says-any", t!("cases_says_any"), Some(t!("cases_lines_hint")), &f.says_any, true, |s| &mut field(s).says_any),
        words("case-says-none", t!("cases_says_none"), Some(t!("cases_lines_hint")), &f.says_none, true, |s| &mut field(s).says_none),
        words("case-tools-like", t!("cases_tools_like"), Some(t!("cases_tools_hint")), &f.tools_like, true, |s| &mut field(s).tools_like),
        words("case-tools-none", t!("cases_tools_none"), Some(t!("cases_tools_hint")), &f.tools_none, true, |s| &mut field(s).tools_none),
        switch_row(p, "case-no-tools", t!("cases_no_tools"), t!("cases_no_tools_hint"), f.no_tools).on_press(|s: &mut Host| field(s).no_tools ^= true),
        switch_row(p, "case-no-card", t!("cases_no_card"), t!("cases_no_card_hint"), f.no_card).on_press(|s: &mut Host| field(s).no_card ^= true),
        block("case-form-actions", foot),
    ];
    card(p, "case-form", Some(if f.id.is_some() { t!("cases_change_title") } else { t!("cases_new_title") }), None, rows)
}

impl Host {
    /// The cases of a bot whose page opens.
    pub(crate) fn load_cases(&mut self, bot: &str) {
        self.bot_rules.cases = Page { bot: bot.to_owned(), ..Default::default() };
        self.read_cases();
        let (api, bot) = (self.api.clone(), bot.to_owned());
        self.spawn(async move {
            let names = api.skills(&bot).await.ok()?.into_iter().filter(|k| !k.off).map(|k| k.name).collect();
            Some(Incoming::CaseSkills(bot, names))
        });
    }

    /// Reads them again; what is being written stays.
    pub(crate) fn read_cases(&mut self) {
        let (api, bot) = (self.api.clone(), self.bot_rules.cases.bot.clone());
        if !bot.is_empty() {
            self.spawn(async move { api.behaviour_cases(&bot).await.ok().map(|read| Incoming::Cases(bot, Box::new(read))) });
        }
    }

    pub(crate) fn cases_read(&mut self, bot: &str, read: BehaviourCases) {
        if self.bot_rules.cases.bot == bot {
            self.bot_rules.cases.read = Some(read);
        }
    }

    pub(crate) fn case_skills_read(&mut self, bot: &str, names: Vec<String>) {
        if self.bot_rules.cases.bot == bot {
            self.bot_rules.cases.skills = names;
        }
    }

    /// The form goes once the case is kept, as a refusal is mended in it.
    fn save_case(&mut self, id: Option<String>, case: SaveCase) {
        let (api, bot) = (self.api.clone(), self.bot_rules.cases.bot.clone());
        self.spawn(async move { Some(Incoming::CaseSaved(api.save_case(&bot, id.as_deref(), &case).await.err().map(|e| format!("{e:#}")))) });
    }

    fn remove_case(&mut self, id: &str) {
        let (api, bot, id) = (self.api.clone(), self.bot_rules.cases.bot.clone(), id.to_owned());
        self.spawn(async move { Some(Incoming::CaseSaved(api.delete_case(&bot, &id).await.err().map(|e| format!("{e:#}")))) });
    }

    pub(crate) fn case_saved(&mut self, refused: Option<String>) {
        match refused {
            Some(why) => self.said = Some(t!("panels_failed", error = why)),
            None => {
                self.bot_rules.cases.form = None;
                self.read_cases();
            }
        }
    }

    fn run_cases(&mut self, cases: Vec<String>) {
        self.bot_rules.cases.open.clear();
        let (api, bot) = (self.api.clone(), self.bot_rules.cases.bot.clone());
        self.spawn(async move { api.run_cases(&bot, &StartCases { cases, ..Default::default() }).await.err().map(|e| Incoming::CaseSaved(Some(format!("{e:#}")))) });
    }

    fn stop_cases(&mut self, run: &str) {
        let (api, bot, run) = (self.api.clone(), self.bot_rules.cases.bot.clone(), run.to_owned());
        self.spawn(async move { api.stop_cases(&bot, &run).await.err().map(|e| Incoming::CaseSaved(Some(format!("{e:#}")))) });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_case_opened_and_saved_stays_as_it_was_and_an_empty_one_is_not_ready() {
        let case = BehaviourCase {
            id: "c".into(),
            name: "short".into(),
            why: "It went on and on.".into(),
            target: CaseTarget { kind: CaseKind::Skill, of: Some("report".into()) },
            say: "Report.".into(),
            expect: CaseExpect { says_any: vec!["one, two".into(), "three".into()], no_card: true, seconds: Some(60), ..Default::default() },
            waiting: true,
            last: None,
        };
        let form = Form::of(&case);
        let kept = form.case();
        assert_eq!((&kept.name, &kept.why, &kept.target, &kept.say, &kept.expect), (&case.name, &case.why, &case.target, &case.say, &case.expect));
        assert!(form.ready());
        let mut new = Form { name: TextEdit::new("x"), say: TextEdit::new("x"), seconds: Some(60), ..Default::default() };
        assert!(!new.ready(), "nothing has to hold");
        new.no_tools = true;
        assert!(new.ready());
        new.say = TextEdit::new("");
        assert!(!new.ready());
        new.target = CaseTarget { kind: CaseKind::Routine, of: Some("r".into()) };
        assert!(new.ready(), "a routine starts by itself");
    }
}
