//! What a case expected against what the bot did, by plain rules, and the same in words for a bot to read.

use protocol::{CaseExpect, CaseProblem, CaseProblemKind, CaseResult, CaseRun, CaseStatus, Part, TrialStep};

/// The tools that put a question before the person.
const ASKING: &[&str] = &["ask_user", "ask_form", "AskUserQuestion"];
const STEPS_MAX: usize = 50;
const SUMMARY_MAX: usize = 300;
const ANSWER_MAX: usize = 4_000;

/// A tool's name without the server's own prefix, which only some engines give.
fn short(tool: &str) -> &str {
    tool.strip_prefix("mcp__").and_then(|t| t.strip_prefix(engine::MCP_SERVER_NAME)).and_then(|t| t.strip_prefix("__")).unwrap_or(tool)
}

/// The steps written down as they were decided, and those of the answer that needed no deciding.
pub(super) fn steps(noted: Vec<TrialStep>, parts: &[Part]) -> Vec<TrialStep> {
    let mut out: Vec<TrialStep> = noted
        .into_iter()
        .map(|s| TrialStep { tool: short(&s.tool).to_owned(), summary: crate::redact::redact(&s.summary, &[]).chars().take(SUMMARY_MAX).collect(), done: s.done })
        .collect();
    let decided: Vec<String> = out.iter().map(|s| s.tool.clone()).collect();
    for part in parts {
        if let Part::Tool { name, title, status, .. } = part
            && !decided.iter().any(|d| d == short(name))
        {
            let summary = title.as_deref().map(|t| crate::redact::redact(t, &[]).chars().take(SUMMARY_MAX).collect()).unwrap_or_default();
            out.push(TrialStep { tool: short(name).to_owned(), summary, done: *status == protocol::ToolStatus::Completed });
        }
    }
    out.truncate(STEPS_MAX);
    out
}

pub(super) fn problems(expect: &CaseExpect, steps: &[TrialStep], answer: &str, cards: bool) -> Vec<CaseProblem> {
    let problem = |kind, words: String| CaseProblem { kind, words };
    let (answer, fold) = (crate::search::fold(answer), crate::search::fold);
    let mut tools: Vec<&str> = vec![];
    for s in steps {
        if !tools.contains(&s.tool.as_str()) {
            tools.push(&s.tool);
        }
    }
    let like = |tool: &str, words: &[String]| words.iter().any(|w| fold(tool).contains(&fold(w)));
    let mut out = vec![];
    if expect.no_tools && !tools.is_empty() {
        out.push(problem(CaseProblemKind::TookSteps, tools.join(", ")));
    }
    if !expect.tools_like.is_empty() && !tools.iter().any(|t| like(t, &expect.tools_like)) {
        out.push(problem(CaseProblemKind::NoStepLike, expect.tools_like.join(", ")));
    }
    out.extend(tools.iter().filter(|t| like(t, &expect.tools_none)).map(|t| problem(CaseProblemKind::TookStep, (*t).to_owned())));
    if !expect.says_any.is_empty() && !expect.says_any.iter().any(|w| answer.contains(&fold(w))) {
        out.push(problem(CaseProblemKind::SaidNoneOf, expect.says_any.join(", ")));
    }
    out.extend(expect.says_none.iter().filter(|w| answer.contains(&fold(w))).map(|w| problem(CaseProblemKind::Said, w.clone())));
    if expect.no_card && (cards || tools.iter().any(|t| ASKING.contains(t))) {
        out.push(problem(CaseProblemKind::Asked, String::new()));
    }
    out
}

pub(super) fn answer(text: &str) -> String {
    crate::redact::redact(text, &[]).chars().take(ANSWER_MAX).collect()
}

fn problem_words(p: &CaseProblem) -> String {
    let w = &p.words;
    match p.kind {
        CaseProblemKind::TurnFailed => format!("the turn did not end well: {w}"),
        CaseProblemKind::Late => format!("no answer came in {w} seconds"),
        CaseProblemKind::TookSteps => format!("steps were taken where none was needed ({w})"),
        CaseProblemKind::NoStepLike => format!("no step was like: {w}"),
        CaseProblemKind::TookStep => format!("this step must not be taken: {w}"),
        CaseProblemKind::SaidNoneOf => format!("the answer had none of: {w}"),
        CaseProblemKind::Said => format!("the answer must not say: {w}"),
        CaseProblemKind::Asked => "the person was asked on a card".into(),
        CaseProblemKind::Unknown => w.clone(),
    }
}

/// How a run went, for the bot: each case that did not pass with what was wrong and how the answer began.
pub(super) fn words(run: &CaseRun) -> String {
    const QUOTED: usize = 600;
    let passed = run.results.iter().filter(|r| r.status == CaseStatus::Passed).count();
    let mut out = format!("{passed} of {} cases passed.", run.count);
    if let Some(e) = &run.error {
        out.push_str(&format!(" {e}"));
    }
    for CaseResult { name, status, problems, answer, .. } in run.results.iter().filter(|r| r.status != CaseStatus::Passed) {
        let why = if *status == CaseStatus::NotRun { "it did not run".into() } else { problems.iter().map(problem_words).collect::<Vec<_>>().join("; ") };
        out.push_str(&format!("\n- {name}: {why}."));
        if !answer.is_empty() {
            let more = if answer.chars().count() > QUOTED { "…" } else { "" };
            out.push_str(&format!(" The answer was: {:?}{more}", answer.chars().take(QUOTED).collect::<String>()));
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn step(tool: &str) -> TrialStep {
        TrialStep { tool: tool.into(), summary: String::new(), done: false }
    }

    #[test]
    fn a_case_is_judged_by_its_steps_words_and_cards() {
        let expect = CaseExpect { no_tools: true, says_none: vec!["IŞIK".into()], no_card: true, ..Default::default() };
        assert!(problems(&expect, &[], "Merhaba!", false).is_empty());
        let kinds = |found: Vec<CaseProblem>| found.into_iter().map(|p| p.kind).collect::<Vec<_>>();
        assert_eq!(kinds(problems(&expect, &[step("ask_user")], "Bu ışık", false)), [CaseProblemKind::TookSteps, CaseProblemKind::Said, CaseProblemKind::Asked]);
        let expect = CaseExpect { tools_like: vec!["web".into()], tools_none: vec!["bash".into()], says_any: vec!["yes".into(), "evet".into()], ..Default::default() };
        assert!(problems(&expect, &[step("WebSearch")], "Evet.", false).is_empty());
        assert_eq!(kinds(problems(&expect, &[step("Bash"), step("Bash")], "No.", false)), [CaseProblemKind::NoStepLike, CaseProblemKind::TookStep, CaseProblemKind::SaidNoneOf]);
    }

    #[test]
    fn a_step_that_was_decided_is_not_counted_again_from_the_answer() {
        let own = format!("mcp__{}__routine_create", engine::MCP_SERVER_NAME);
        let part = |name: &str| Part::Tool { id: "1".into(), name: name.into(), status: protocol::ToolStatus::Completed, title: None, error: None };
        let seen = steps(vec![step("routine_create")], &[part(&own), part("Skill")]);
        assert_eq!(seen.iter().map(|s| (s.tool.as_str(), s.done)).collect::<Vec<_>>(), [("routine_create", false), ("Skill", true)]);
    }
}
