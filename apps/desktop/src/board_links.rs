//! How the board's tasks hang together: in an open task, the one it is part of, the ones it waits for and its own
//! parts, each opened with a press; on a card, the same in a few words.

use protocol::{EditTask, NewTask, Task, TaskStatus};
use rune::tok::type_;
use rune::{El, TextEdit, TextStyle, col, el, icon, row, spacer, text, text_input};
use session_view::palette::Pal;

use crate::botpage::labelled;
use crate::panels::Loaded;
use crate::text::t;
use crate::{Host, shell};

/// How many tasks a search offers at once.
const OFFERED: usize = 6;

/// What is being written about the open task's links.
#[derive(Default)]
pub struct Links {
    /// For a new task, until it is made: the one it is part of.
    pub parent: Option<String>,
    /// Words looking for a task to be part of, and for one to wait for.
    pub part_of: TextEdit,
    pub waits_for: TextEdit,
    /// The title of a new part being typed.
    pub subtask: TextEdit,
}

/// Which of the two links a task is picked for.
#[derive(Clone, Copy, PartialEq)]
enum Link {
    PartOf,
    WaitsFor,
}

fn by_id<'a>(s: &'a Host, id: &str) -> Option<&'a Task> {
    s.store.tasks().iter().find(|t| t.id == id)
}

/// The parts of `id`, in the order they were opened.
fn parts<'a>(s: &'a Host, id: &str) -> Vec<&'a Task> {
    let mut out: Vec<&Task> = s.store.tasks().iter().filter(|t| t.parent.as_deref() == Some(id)).collect();
    out.sort_by_key(|t| t.number);
    out
}

/// Whether a task `t` waits for is not done yet, as the server sees it.
pub(crate) fn waits(s: &Host, t: &Task) -> bool {
    t.status == TaskStatus::Todo && t.needs.iter().filter_map(|n| by_id(s, n)).any(|n| n.status != TaskStatus::Done)
}

/// Whether linking `t` to `other` would lead back to `t`: the server refuses it, so it is not offered.
fn circles(s: &Host, t: &str, other: &str, link: Link) -> bool {
    let (mut seen, mut open) = (vec![], vec![other.to_owned()]);
    while let Some(id) = open.pop() {
        if id == t {
            return true;
        }
        if seen.contains(&id) {
            continue;
        }
        if let Some(x) = by_id(s, &id) {
            match link {
                Link::PartOf => open.extend(x.parent.clone()),
                Link::WaitsFor => open.extend(x.needs.iter().cloned()),
            }
        }
        seen.push(id);
    }
    false
}

/// The task a card belongs under, as words the board's search also finds it by.
pub(crate) fn parent_words(s: &Host, t: &Task) -> String {
    t.parent.as_deref().and_then(|p| by_id(s, p)).map_or_else(String::new, |p| format!("#{} {}", p.number, p.title))
}

/// What a card says of its task's links: the task it is part of, how many of its parts are done, that it waits.
pub(crate) fn marks(s: &Host, p: &Pal, t: &Task) -> Vec<El> {
    let faint = |words: String| text(words).font(type_::LABEL).color(p.faint);
    let mut out = vec![];
    if let Some(parent) = t.parent.as_deref().and_then(|x| by_id(s, x)) {
        out.push(faint(t!("board_part_of_number", number = parent.number)));
    }
    let parts = parts(s, &t.id);
    if !parts.is_empty() {
        let done = parts.iter().filter(|x| x.status == TaskStatus::Done).count();
        out.push(faint(t!("board_parts_done", done = done, all = parts.len())));
    }
    if waits(s, t) {
        out.push(faint(t!("board_waiting").to_owned()));
    }
    out
}

impl Host {
    fn link(&mut self, id: Option<&str>, other: Option<&str>, link: Link) {
        match (id, link) {
            (None, _) => self.board.links.parent = other.map(str::to_owned),
            (Some(id), Link::PartOf) => self.edit_task(id, EditTask { parent: Some(other.unwrap_or_default().to_owned()), ..Default::default() }),
            (Some(id), Link::WaitsFor) => {
                let Some(mut needs) = by_id(self, id).map(|t| t.needs.clone()) else { return };
                needs.extend(other.map(str::to_owned));
                self.edit_task(id, EditTask { needs: Some(needs), ..Default::default() });
            }
        }
        self.board.links.part_of = TextEdit::new("");
        self.board.links.waits_for = TextEdit::new("");
    }

    fn unlink(&mut self, id: Option<&str>, other: &str, link: Link) {
        match (id, link) {
            (Some(id), Link::WaitsFor) => {
                let Some(t) = by_id(self, id) else { return };
                let needs = t.needs.iter().filter(|n| *n != other).cloned().collect();
                self.edit_task(id, EditTask { needs: Some(needs), ..Default::default() });
            }
            _ => self.link(id, None, link),
        }
    }

    fn add_part(&mut self, parent: &str) {
        let title = self.board.links.subtask.text.split_whitespace().collect::<Vec<_>>().join(" ");
        if title.is_empty() {
            return;
        }
        self.board.links.subtask = TextEdit::new("");
        let (api, new) = (self.api.clone(), NewTask { title, parent: Some(parent.to_owned()), ..Default::default() });
        self.act(async move { Ok(Loaded::TaskSaved(api.new_task(&new).await?)) });
    }
}

/// A linked task as a chip that opens it, with a cross that takes the link away.
fn chip(p: &Pal, of: Option<&str>, t: &Task, link: Link) -> El {
    let (open, other, of) = (t.id.clone(), t.id.clone(), of.map(str::to_owned));
    row()
        .key(format!("link-{}", t.id))
        .gap(2.0)
        .pl(8.0)
        .max_w(370.0)
        .min_w(0.0)
        .radius(6.0)
        .center_y()
        .fill(shell::soft(p))
        .child(
            row()
                .key("link-open")
                .role("button")
                .label(format!("#{} {}", t.number, t.title))
                .gap(6.0)
                .min_w(0.0)
                .center_y()
                .child(crate::board::status_dot(p, t.status))
                .child(text(format!("#{} {}", t.number, t.title)).font(type_::LABEL).color(p.text).max_lines(1).min_w(0.0))
                .on_press(move |s: &mut Host| s.open_task(&open)),
        )
        .child(
            el().key("link-remove")
                .role("button")
                .label(t!("board_unlink", number = t.number, title = t.title))
                .w(24.0)
                .h(24.0)
                .radius(6.0)
                .center()
                .hover(p.layer2)
                .child(icon(&shell::X, 12.0).color(p.muted))
                .on_press(move |s: &mut Host| s.unlink(of.as_deref(), &other, link)),
        )
}

/// A field that looks for a task by its words or number, and the first that match under it.
fn finder(s: &Host, p: &Pal, of: Option<&Task>, link: Link) -> El {
    let (key, value, get): (_, _, fn(&mut Host) -> &mut TextEdit) = match link {
        Link::PartOf => ("part-of", &s.board.links.part_of, |s| &mut s.board.links.part_of),
        Link::WaitsFor => ("waits-for", &s.board.links.waits_for, |s| &mut s.board.links.waits_for),
    };
    let find = value.text.trim();
    let mut found: Vec<&Task> = vec![];
    if !find.is_empty() {
        found = s
            .store
            .tasks()
            .iter()
            .filter(|t| !matches!(t.status, TaskStatus::Done | TaskStatus::WontDo))
            .filter(|t| crate::discover::found(find, &[&format!("#{}", t.number), &t.title]))
            .filter(|t| of.is_none_or(|of| !of.needs.contains(&t.id) && !circles(s, &of.id, &t.id, link)))
            .collect();
        found.sort_by_key(|t| std::cmp::Reverse(t.number));
        found.truncate(OFFERED);
    }
    let field = if of.is_none() {
        // Among the form's other fields it looks like one of them.
        crate::botpage::input(p, key, t!("board_find_task"), t!("board_find_task"), value, false, get)
    } else {
        let field = text_input(value, type_::BODY)
            .key(format!("{key}-find"))
            .label(t!("board_find_task"))
            .single_line()
            .color(p.text)
            .placeholder(t!("board_find_task"), p.faint)
            .on_edit(get)
            .w_full();
        el().key("finder-field").w_full().px(8.0).py(4.0).radius(8.0).hover(shell::soft(p)).child(field)
    };
    let mut c = col().key(format!("{key}-finder")).w_full().gap(2.0).child(field);
    if !find.is_empty() && found.is_empty() {
        c = c.child(el().px(8.0).py(4.0).child(text(t!("board_no_task_found")).font(type_::LABEL).color(p.faint)));
    }
    for t in found {
        let (of, id) = (of.map(|t| t.id.clone()), t.id.clone());
        c = c.child(line(p, format!("found-{}", t.id), t).on_press(move |s: &mut Host| s.link(of.as_deref(), Some(&id), link)));
    }
    c
}

/// A task on one line that takes a press.
fn line(p: &Pal, key: String, t: &Task) -> El {
    let done = matches!(t.status, TaskStatus::Done | TaskStatus::WontDo);
    row()
        .key(key)
        .role("button")
        .label(format!("#{} {}", t.number, t.title))
        .w_full()
        .min_h(32.0)
        .gap(8.0)
        .px(8.0)
        .radius(8.0)
        .center_y()
        .hover(shell::soft(p))
        .child(crate::board::status_dot(p, t.status))
        .child(text(format!("#{}", t.number)).font(type_::LABEL).color(p.faint))
        .child(text(t.title.clone()).color(if done { p.muted } else { p.text }).max_lines(1).grow(1.0).min_w(0.0))
}

/// The task it is part of: its chip, or a field to find one. `t` is none for a new task.
pub(crate) fn part_of(s: &Host, p: &Pal, t: Option<&Task>) -> El {
    let parent = t.map_or(s.board.links.parent.as_deref(), |t| t.parent.as_deref()).and_then(|x| by_id(s, x));
    match parent {
        Some(parent) => row().key("task-part-of").w_full().px(8.0).child(chip(p, t.map(|t| t.id.as_str()), parent, Link::PartOf)),
        None => finder(s, p, t, Link::PartOf),
    }
}

/// "Part of" as a field of the new-task form.
pub(crate) fn part_of_field(s: &Host, p: &Pal) -> El {
    labelled(p, "task-part-of-field", t!("board_part_of"), None).child(part_of(s, p, None))
}

/// The tasks it waits for as chips, and a field to add one.
pub(crate) fn waits_for(s: &Host, p: &Pal, t: &Task) -> El {
    let mut c = col().key("task-waits-for").w_full().gap(4.0);
    if !t.needs.is_empty() {
        let mut chips = row().key("waits-for-chips").w_full().gap(6.0).px(8.0).flex_wrap();
        for need in t.needs.iter().filter_map(|n| by_id(s, n)) {
            chips = chips.child(chip(p, Some(&t.id), need, Link::WaitsFor));
        }
        c = c.child(chips);
    }
    c.child(finder(s, p, Some(t), Link::WaitsFor))
}

/// Its parts, each opened with a press, how many are done, and a field where a title and Return adds one.
pub(crate) fn parts_section(s: &Host, p: &Pal, t: &Task) -> El {
    let parts = parts(s, &t.id);
    let mut head = row().key("task-parts-head").w_full().h(24.0).gap(6.0).center_y().child(text(t!("board_parts")).font(TextStyle::new(12.0, 500.0)).color(p.muted));
    if !parts.is_empty() {
        let done = parts.iter().filter(|x| x.status == TaskStatus::Done).count();
        head = head.child(spacer()).child(text(t!("board_parts_done", done = done, all = parts.len())).font(type_::LABEL).color(p.faint));
    }
    let mut c = col().key("task-parts").w_full().gap(2.0).child(head);
    for x in parts {
        let id = x.id.clone();
        let mut r = line(p, format!("part-{}", x.id), x);
        if let Some(bot) = x.bot.as_deref().and_then(|b| s.store.bots().iter().find(|y| y.id == b)) {
            r = r.child(shell::avatar(bot, 20.0));
        }
        c = c.child(r.on_press(move |s: &mut Host| s.open_task(&id)));
    }
    let parent = t.id.clone();
    c.child(
        el().key("part-add").w_full().px(8.0).py(4.0).radius(8.0).hover(shell::soft(p)).child(
            text_input(&s.board.links.subtask, type_::BODY)
                .key("part-add-input")
                .label(t!("board_add_part"))
                .single_line()
                .max_len(200)
                .color(p.text)
                .placeholder(t!("board_add_part"), p.faint)
                .on_edit(|s: &mut Host| &mut s.board.links.subtask)
                .on_submit(move |s: &mut Host, _| s.add_part(&parent))
                .w_full(),
        ),
    )
}
