//! The file the open chat's bot is writing, on one line over the composer while it writes it: the file and how many lines
//! there are so far. A press shows the last of them, so a file that goes the wrong way is seen, and stopped, before all
//! of it is written. Closed until asked for, as most files are not followed line by line.

use crate::Host;
use crate::shell::{CHEVRON_DOWN, FILE};
use crate::text::{plural, t};
use rune::{El, TextStyle, col, icon, row, spacer, text};
use session_view::palette::Pal;

/// How many lines an open bar has room for, the same from the first on so the chat above does not move with each.
const ROOM: usize = 8;
const LINE_H: f32 = 17.0;

pub(crate) fn bar(s: &Host, p: &Pal) -> Option<El> {
    let w = s.store.writing(s.chat.as_deref()?)?;
    let open = s.writing_open;
    let label = if open { t!("writing_hide") } else { t!("writing_show") };
    let head = row()
        .key("writing-head")
        .role("button")
        .label(label)
        .help(label)
        .h(34.0)
        .px(12.0)
        .gap(8.0)
        .center_y()
        .min_w(0.0)
        .child(icon(&FILE, 14.0).color(p.muted))
        .child(text(name(&w.path).to_owned()).font(TextStyle::new(13.0, 500.0)).color(p.text).truncate().shrink().min_w(0.0))
        .child(text(plural!("writing_lines", u64::from(w.lines))).font(TextStyle::new(12.0, 400.0)).color(p.muted))
        .child(spacer())
        .child(icon(&CHEVRON_DOWN, 14.0).color(p.muted).rotate(if open { 0.0 } else { std::f32::consts::PI }))
        .on_press(|s: &mut Host| s.writing_open = !s.writing_open);
    let mut out = col().key("writing").mx(16.0).mb(6.0).py(2.0).radius(10.0).fill(p.layer1).border(1.0, p.border).child(head);
    if open {
        let mut lines = col().key("writing-lines").w_full().h(LINE_H * ROOM as f32 + 8.0).px(12.0);
        for (i, line) in last(&w.text).into_iter().enumerate() {
            let words = text(line).font(TextStyle::new(12.0, 400.0).mono().lh(LINE_H)).color(p.muted).truncate();
            lines = lines.child(row().key(format!("writing-{i}")).w_full().h(LINE_H).min_w(0.0).child(words));
        }
        out = out.child(lines);
    }
    Some(out)
}

/// The file's own name, on a server of either kind of path.
fn name(path: &str) -> &str {
    path.rsplit(['/', '\\']).find(|p| !p.is_empty()).unwrap_or(path)
}

/// The last lines there is room for, with a tab as wide as it is in code.
fn last(written: &str) -> Vec<String> {
    let lines: Vec<&str> = written.lines().collect();
    lines.iter().skip(lines.len().saturating_sub(ROOM)).map(|l| l.replace('\t', "    ")).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_is_named_without_its_folders_and_only_its_last_lines_show() {
        assert_eq!(name("/home/a/site/index.html"), "index.html");
        assert_eq!(name(r"C:\site\index.html"), "index.html");
        let written: String = (1..=12).map(|n| format!("\t{n}\n")).collect();
        assert_eq!(last(&written).len(), ROOM);
        assert_eq!(last(&written).last().map(String::as_str), Some("    12"));
        assert_eq!(last("one"), ["one"]);
    }
}
