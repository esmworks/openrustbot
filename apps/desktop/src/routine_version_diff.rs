//! What one save of a routine changed, beside its line in the versions list: the instruction lines taken out and put
//! in, the steps added, taken out or changed, and the model. It reads two versions the server already sent.

use protocol::{RoutineStep, RoutineVersion};
use rune::{El, TextStyle, col, text};
use session_view::palette::Pal;

use crate::Host;
use crate::text::t;

/// A line of the instruction as the save left it.
#[derive(Debug, PartialEq)]
pub enum Line<'a> {
    Out(&'a str),
    In(&'a str),
}

/// The lines taken out of `before` and put into `after`, in the order they read; lines both keep are left out.
pub fn lines<'a>(before: &'a str, after: &'a str) -> Vec<Line<'a>> {
    let a: Vec<&str> = before.lines().collect();
    let b: Vec<&str> = after.lines().collect();
    // The longest run both share, by a table of the longest shared tail from each pair of lines.
    let mut tail = vec![vec![0u32; b.len() + 1]; a.len() + 1];
    for i in (0..a.len()).rev() {
        for j in (0..b.len()).rev() {
            tail[i][j] = if a[i] == b[j] { tail[i + 1][j + 1] + 1 } else { tail[i + 1][j].max(tail[i][j + 1]) };
        }
    }
    let (mut i, mut j, mut out) = (0, 0, Vec::new());
    while i < a.len() || j < b.len() {
        if i < a.len() && j < b.len() && a[i] == b[j] {
            i += 1;
            j += 1;
        } else if i < a.len() && (j == b.len() || tail[i + 1][j] >= tail[i][j + 1]) {
            out.push(Line::Out(a[i]));
            i += 1;
        } else {
            out.push(Line::In(b[j]));
            j += 1;
        }
    }
    out
}

/// What the save did to the steps, a line for each step added, taken out or changed, by its title.
fn steps(s: &Host, before: &[RoutineStep], after: &[RoutineStep]) -> Vec<String> {
    let mut said = Vec::new();
    for (n, st) in after.iter().enumerate() {
        let title = crate::routine_flow::step_title(s, st);
        match before.iter().find(|b| b.id == st.id) {
            None => said.push(t!("routine_diff_step_added", n = n + 1, title = title)),
            Some(b) if b != st => said.push(t!("routine_diff_step_changed", n = n + 1, title = title)),
            Some(_) => {}
        }
    }
    for st in before.iter().filter(|b| !after.iter().any(|a| a.id == b.id)) {
        said.push(t!("routine_diff_step_removed", title = crate::routine_flow::step_title(s, st)));
    }
    said
}

/// What `after` changed from `before`, the version saved just ahead of it.
pub fn view(s: &Host, p: &Pal, key: &str, before: &RoutineVersion, after: &RoutineVersion) -> El {
    let mut out = col().key(format!("diff-{key}")).w_full().gap(4.0).px(12.0).py(8.0);
    let words = lines(&before.prompt, &after.prompt);
    let small = TextStyle::new(13.0, 400.0);
    for (i, line) in words.iter().enumerate() {
        let (mark, said, color) = match line {
            Line::Out(l) => ("−", l, p.danger),
            Line::In(l) => ("+", l, p.success),
        };
        out = out.child(text(format!("{mark} {said}")).key(format!("diff-line-{i}")).font(small).color(color).wrap());
    }
    let mut other = steps(s, &before.steps, &after.steps);
    if before.model != after.model {
        let name = |m: &Option<String>| m.clone().unwrap_or_else(|| t!("routine_diff_model_bot").into());
        other.push(t!("routine_diff_model", from = name(&before.model), to = name(&after.model)));
    }
    for (i, said) in other.iter().enumerate() {
        out = out.child(text(said.clone()).key(format!("diff-other-{i}")).font(small).color(p.muted).wrap());
    }
    if words.is_empty() && other.is_empty() {
        out = out.child(text(t!("routine_diff_none")).font(small).color(p.muted).wrap());
    }
    out
}

#[cfg(test)]
mod tests {
    use super::{Line, lines};

    #[test]
    fn a_save_shows_only_the_lines_it_took_out_and_put_in() {
        let before = "Read my mail.\nList what needs me.\nKeep it short.";
        let after = "Read my mail.\nList what needs me today.\nKeep it short.\nSay who wrote it.";
        assert_eq!(
            lines(before, after),
            vec![Line::Out("List what needs me."), Line::In("List what needs me today."), Line::In("Say who wrote it.")]
        );
        assert!(lines(before, before).is_empty());
        assert_eq!(lines("", "One line"), vec![Line::In("One line")]);
    }
}
