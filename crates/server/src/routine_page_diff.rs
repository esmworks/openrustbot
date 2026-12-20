//! What a watched page or tool took out and added since the last look, so the run it starts is told the change and
//! not only the whole text it must compare itself.

use std::collections::HashMap;

/// How much of the last look is kept to compare the next one with.
pub const KEPT: usize = 20_000;
/// How much of the change a run is given.
const SHOWN: usize = 3000;
/// A line longer than this is compared sentence by sentence: a page read as text may be one long line.
const LINE_LONG: usize = 300;

/// The pieces a text is compared by: its lines, and the sentences of a long line, trimmed and not empty.
fn pieces(text: &str) -> Vec<&str> {
    let mut out = vec![];
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        if line.chars().count() <= LINE_LONG {
            out.push(line);
            continue;
        }
        let mut start = 0;
        for (i, _) in line.match_indices(['.', '!', '?']) {
            let end = i + 1;
            if line.get(end..end + 1).is_none_or(|c| c == " ") {
                if let Some(s) = line.get(start..end).map(str::trim).filter(|s| !s.is_empty()) {
                    out.push(s);
                }
                start = end;
            }
        }
        if let Some(s) = line.get(start..).map(str::trim).filter(|s| !s.is_empty()) {
            out.push(s);
        }
    }
    out
}

/// The pieces of `a` that `b` does not hold as many times, in `a`'s order.
fn missing<'a>(a: &[&'a str], b: &[&str]) -> Vec<&'a str> {
    let mut left: HashMap<&str, usize> = HashMap::new();
    for p in b {
        *left.entry(p).or_default() += 1;
    }
    a.iter()
        .filter(|p| match left.get_mut(*p) {
            Some(n) if *n > 0 => {
                *n -= 1;
                false
            }
            _ => true,
        })
        .copied()
        .collect()
}

/// What was taken out and what was added, a piece a line, up to [`SHOWN`] characters; none when only the order
/// changed or nothing was kept to compare with. `now` is compared as far as the last look was kept ([`kept`]): what
/// lies past it was never kept, so it would all read as added.
pub fn changes(before: Option<&str>, now: &str) -> Option<String> {
    let before = before?;
    let cut = now.chars().count() > KEPT;
    let now = kept(now);
    let (mut old, mut new) = (pieces(before), pieces(&now));
    // A text cut where it was kept may end in part of a line, which a change before it moves: that part says nothing.
    if before.chars().count() >= KEPT {
        old.pop();
    }
    if cut {
        new.pop();
    }
    let (out, added) = (missing(&old, &new), missing(&new, &old));
    if out.is_empty() && added.is_empty() {
        return None;
    }
    let mut said = String::new();
    for (title, lines, mark) in [("Taken out:", &out, "- "), ("Added:", &added, "+ ")] {
        if lines.is_empty() {
            continue;
        }
        said.push_str(title);
        said.push('\n');
        for l in lines.iter() {
            if said.chars().count() + l.chars().count() > SHOWN {
                said.push_str("…\n");
                break;
            }
            said.push_str(mark);
            said.push_str(l);
            said.push('\n');
        }
    }
    Some(said.trim_end().to_owned())
}

/// The text as it is kept for the next look.
pub fn kept(text: &str) -> String {
    text.chars().take(KEPT).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_taken_out_and_added_is_told_line_by_line_and_sentence_by_sentence() {
        let before = "Fiyat: 100 TL\nStokta\nKargo ücretsiz";
        let now = "Fiyat: 90 TL\nStokta\nKargo ücretsiz\nYeni renk";
        assert_eq!(changes(Some(before), now).unwrap(), "Taken out:\n- Fiyat: 100 TL\nAdded:\n+ Fiyat: 90 TL\n+ Yeni renk");
        assert_eq!(changes(Some("a\nb"), "b\na"), None, "only the order changed");
        assert_eq!(changes(None, now), None, "nothing kept to compare with");

        let long = |s: &str| format!("{} The sale ends {s}. {}", "Words. ".repeat(50), "More words here.");
        let said = changes(Some(&long("Friday")), &long("Sunday")).unwrap();
        assert_eq!(said, "Taken out:\n- The sale ends Friday.\nAdded:\n+ The sale ends Sunday.");
    }

    #[test]
    fn a_page_longer_than_what_is_kept_tells_only_its_change() {
        let page = |price: &str| format!("Fiyat: {price} TL\n{}", (0..3000).map(|i| format!("satır {i}\n")).collect::<String>());
        let before = page("100");
        assert!(before.chars().count() > KEPT);
        assert_eq!(changes(Some(&kept(&before)), &page("90")).unwrap(), "Taken out:\n- Fiyat: 100 TL\nAdded:\n+ Fiyat: 90 TL");
    }

    #[test]
    fn a_large_change_is_cut() {
        let now: String = (0..2000).map(|i| format!("line {i}\n")).collect();
        let said = changes(Some(""), &now).unwrap();
        assert!(said.chars().count() <= SHOWN + 10 && said.ends_with('…'), "{}", said.len());
    }
}
