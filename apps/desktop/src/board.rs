//! Görevler: the person's board in five columns. A card dragged to another column changes its status; a card
//! pressed opens a panel that slides over the right of the board, so the columns keep their width while a task is
//! read. There its title, description, status, priority, bot and labels change, and the person and its bot write to
//! each other. A task given to a bot starts the bot; its reply comes back as a comment.

use protocol::{EditTask, NewTask, Task, TaskPriority, TaskStatus};
use rune::tok::type_;
use rune::{Color, DragPayload, El, ScrollSpec, TextEdit, TextStyle, Tx, auto_grow, col, el, icon, row, spacer, text, text_input};
use rune_kit::{Select, SelectAppearance};
use session_view::dock::{Variant, button};
use session_view::palette::Pal;

use crate::botpage::{input, labelled, round};
use crate::panels::Loaded;
use crate::text::{plural, t};
use crate::ui::{self, Ask, YesFor};
use crate::{Host, shell};

/// How wide the task's panel is over the board.
const SIDE_W: f32 = 560.0;
/// How wide a property's name is beside its value in the panel.
const PROPERTY_W: f32 = 120.0;
/// How many labels a task may have, as the server keeps them.
const MAX_LABELS: usize = 10;

/// The columns, left to right; a task dropped as won't do shows under done.
fn column_list() -> [(TaskStatus, &'static str); 5] {
    [
        (TaskStatus::Todo, t!("board_status_todo")),
        (TaskStatus::InProgress, t!("board_status_in_progress")),
        (TaskStatus::InReview, t!("board_status_in_review")),
        (TaskStatus::Blocked, t!("board_status_blocked")),
        (TaskStatus::Done, t!("board_status_done")),
    ]
}

fn status_list() -> [(TaskStatus, &'static str); 6] {
    [
        (TaskStatus::Todo, t!("board_status_todo")),
        (TaskStatus::InProgress, t!("board_status_in_progress")),
        (TaskStatus::InReview, t!("board_status_in_review")),
        (TaskStatus::Blocked, t!("board_status_blocked")),
        (TaskStatus::Done, t!("board_status_done")),
        (TaskStatus::WontDo, t!("board_status_wont_do")),
    ]
}

fn priority_list() -> [(TaskPriority, &'static str); 4] {
    [
        (TaskPriority::Low, t!("board_priority_low")),
        (TaskPriority::Normal, t!("board_priority_normal")),
        (TaskPriority::High, t!("board_priority_high")),
        (TaskPriority::Urgent, t!("board_priority_urgent")),
    ]
}

fn no_bot() -> &'static str {
    t!("board_no_bot")
}

/// A card being dragged to another column.
struct DraggedTask(String);

#[derive(Default)]
pub struct Board {
    /// Whether the board was read since the page opened.
    pub read: bool,
    /// The task open over the board.
    pub open: Option<String>,
    /// A new task is being written over the board.
    pub new: bool,
    pub title: TextEdit,
    pub description: TextEdit,
    /// The open task's description is being written; read as Markdown otherwise.
    pub writing: bool,
    /// A label being typed for the open task.
    pub label: TextEdit,
    pub comment: TextEdit,
    /// For a new task, until it is made.
    pub priority: TaskPriority,
    pub bot: Option<String>,
    /// Which menu is open: status, priority or bot.
    pub menu: Option<&'static str>,
    pub busy: bool,
    pub dragging: Option<String>,
    pub drop_on: Option<TaskStatus>,
    pub links: crate::board_links::Links,
    pub own_branch: crate::task_checks::own_branch::Seen,
    /// Words the board's tasks are narrowed to: in a title, description, label, bot's name or `#number`,
    /// or in the title or number of the task it is part of.
    pub find: TextEdit,
}

/// Whether a task holds every word looked for, in any of its words, labels, its bot's name or its number.
fn shows(s: &Host, t: &Task) -> bool {
    let find = s.board.find.text.trim();
    if find.is_empty() {
        return true;
    }
    let bot = t.bot.as_deref().and_then(|b| s.store.bots().iter().find(|x| x.id == b)).map_or("", |b| b.name.as_str());
    let number = format!("#{}", t.number);
    let parent = crate::board_links::parent_words(s, t);
    let mut hay = vec![t.title.as_str(), t.description.as_str(), bot, number.as_str(), parent.as_str()];
    hay.extend(t.labels.iter().map(String::as_str));
    crate::discover::found(find, &hay)
}

fn status_name(s: TaskStatus) -> &'static str {
    status_list().iter().find(|(x, _)| *x == s).map_or(t!("board_status_unknown"), |(_, n)| *n)
}

fn priority_name(p: TaskPriority) -> &'static str {
    priority_list().iter().find(|(x, _)| *x == p).map_or(t!("board_priority_normal"), |(_, n)| *n)
}

/// The column a task stands in.
fn column_of(s: TaskStatus) -> TaskStatus {
    if s == TaskStatus::WontDo { TaskStatus::Done } else { s }
}

/// Whether nobody works on the task any more.
fn closed(s: TaskStatus) -> bool {
    matches!(s, TaskStatus::Done | TaskStatus::WontDo)
}

/// The colour that marks a status, so a column and an open task say where they stand at a glance.
fn status_color(p: &Pal, s: TaskStatus) -> Color {
    match s {
        TaskStatus::Todo => p.faint,
        TaskStatus::InProgress => shell::hex("#3b82f6"),
        TaskStatus::InReview => shell::hex("#a855f7"),
        TaskStatus::Blocked => shell::hex("#ef4444"),
        TaskStatus::Done => shell::hex("#22c55e"),
        TaskStatus::WontDo | TaskStatus::Unknown => p.faint,
    }
}

pub(crate) fn status_dot(p: &Pal, s: TaskStatus) -> El {
    el().w(10.0).h(10.0).radius(5.0).fill(status_color(p, s))
}

/// A description as one plain line for a card: Markdown marks and line breaks would only add noise there.
fn snippet(words: &str) -> String {
    let mut out = String::new();
    let mut in_code = false;
    for line in words.lines() {
        if line.trim_start().starts_with("```") {
            in_code = !in_code;
            continue;
        }
        if in_code {
            continue;
        }
        // Marks of emphasis and headings go; a lone `_` or `*` stays, as it is often part of a name (`bakiye_kontrol.js`).
        let line = line.trim_start().trim_start_matches(['#', '>', '|']);
        let plain = ["**", "__", "~~", "`", "|"].iter().fold(line.to_owned(), |l, m| l.replace(m, ""));
        let plain = plain.split_whitespace().collect::<Vec<_>>().join(" ");
        if plain.is_empty() {
            continue;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(&plain);
        if out.chars().count() > 240 {
            break;
        }
    }
    out
}

impl Host {
    pub(crate) fn ask_tasks(&self) {
        let api = self.api.clone();
        self.job(async move { Ok(Loaded::Tasks(api.tasks().await?.tasks)) });
    }

    pub(crate) fn tasks_loaded(&mut self, tasks: Vec<Task>) {
        self.store.set_tasks(tasks);
        self.board.read = true;
    }

    fn task(&self, id: &str) -> Option<&Task> {
        self.store.tasks().iter().find(|t| t.id == id)
    }

    pub(crate) fn open_task(&mut self, id: &str) {
        let Some(t) = self.task(id) else { return };
        let (title, description) = (TextEdit::new(&t.title), TextEdit::new(&t.description));
        let b = &mut self.board;
        b.open = Some(id.to_owned());
        b.new = false;
        b.title = title;
        b.description = description;
        b.writing = false;
        b.label = TextEdit::new("");
        b.comment = TextEdit::new("");
        b.links = Default::default();
        b.menu = None;
    }

    fn new_task_form(&mut self) {
        let b = &mut self.board;
        b.open = None;
        b.new = true;
        b.title = TextEdit::new("");
        b.description = TextEdit::new("");
        b.writing = false;
        b.label = TextEdit::new("");
        b.comment = TextEdit::new("");
        b.priority = TaskPriority::Normal;
        b.bot = None;
        b.links = Default::default();
        b.menu = None;
    }

    fn close_task(&mut self) {
        self.board.open = None;
        self.board.new = false;
        self.board.writing = false;
        self.board.menu = None;
    }

    /// Takes a task as the server gave it back.
    pub(crate) fn task_saved(&mut self, task: Task) {
        self.board.busy = false;
        let made = self.board.new;
        let id = task.id.clone();
        self.store.apply(protocol::ServerMsg::Task { rev: 0, person: String::new(), task: Box::new(task) });
        if made {
            self.open_task(&id);
        } else if self.board.open.as_deref() == Some(id.as_str()) {
            self.board.comment = TextEdit::new("");
        }
    }

    pub(crate) fn task_gone(&mut self, id: String) {
        self.board.busy = false;
        if self.board.open.as_deref() == Some(id.as_str()) {
            self.close_task();
        }
        self.store.apply(protocol::ServerMsg::TaskDeleted { rev: 0, person: String::new(), id });
        self.say(t!("board_deleted"), None);
    }

    pub(crate) fn edit_task(&mut self, id: &str, change: EditTask) {
        let (api, id) = (self.api.clone(), id.to_owned());
        self.act(async move { Ok(Loaded::TaskSaved(api.edit_task(&id, &change).await?)) });
    }

    fn create_task(&mut self) {
        let b = &self.board;
        let title = b.title.text.trim().to_owned();
        if title.is_empty() {
            self.say(t!("board_need_title"), None);
            return;
        }
        let new = NewTask {
            title,
            description: b.description.text.trim().to_owned(),
            priority: Some(b.priority),
            bot: b.bot.clone(),
            parent: b.links.parent.clone(),
            ..Default::default()
        };
        self.board.busy = true;
        let api = self.api.clone();
        self.act(async move { Ok(Loaded::TaskSaved(api.new_task(&new).await?)) });
    }

    /// The open task's title as written in the panel, kept when the field is left or Return pressed.
    fn save_title(&mut self) {
        let Some(t) = self.board.open.as_deref().and_then(|id| self.task(id)) else { return };
        let (id, before) = (t.id.clone(), t.title.clone());
        let title = self.board.title.text.split_whitespace().collect::<Vec<_>>().join(" ");
        if title.is_empty() {
            self.board.title = TextEdit::new(&before);
            self.say(t!("board_need_title"), None);
            return;
        }
        if title != before {
            self.edit_task(&id, EditTask { title: Some(title), ..Default::default() });
        }
    }

    fn write_description(&mut self) {
        let Some(t) = self.board.open.as_deref().and_then(|id| self.task(id)) else { return };
        self.board.description = TextEdit::new(&t.description);
        self.board.writing = true;
    }

    fn save_description(&mut self) {
        let Some(t) = self.board.open.as_deref().and_then(|id| self.task(id)) else { return };
        let (id, before) = (t.id.clone(), t.description.clone());
        let description = self.board.description.text.trim().to_owned();
        self.board.writing = false;
        if description != before {
            self.edit_task(&id, EditTask { description: Some(description), ..Default::default() });
        }
    }

    /// The label typed in the panel, added unless the task has it already in any case.
    fn add_label(&mut self) {
        let word = self.board.label.text.split_whitespace().collect::<Vec<_>>().join(" ");
        self.board.label = TextEdit::new("");
        let Some(t) = self.board.open.as_deref().and_then(|id| self.task(id)) else { return };
        let same = |l: &String| l.to_lowercase() == word.to_lowercase();
        if word.is_empty() || t.labels.iter().any(same) || t.labels.len() >= MAX_LABELS {
            return;
        }
        let (id, mut labels) = (t.id.clone(), t.labels.clone());
        labels.push(word);
        self.edit_task(&id, EditTask { labels: Some(labels), ..Default::default() });
    }

    fn remove_label(&mut self, id: &str, label: &str) {
        let Some(t) = self.task(id) else { return };
        let labels: Vec<String> = t.labels.iter().filter(|l| *l != label).cloned().collect();
        self.edit_task(id, EditTask { labels: Some(labels), ..Default::default() });
    }

    fn send_comment(&mut self, id: &str) {
        let words = self.board.comment.text.trim().to_owned();
        if words.is_empty() || self.board.busy {
            return;
        }
        self.board.busy = true;
        let (api, id) = (self.api.clone(), id.to_owned());
        self.act(async move { Ok(Loaded::TaskSaved(api.comment_task(&id, &words).await?)) });
    }

    fn move_task(&mut self, id: &str, to: TaskStatus) {
        let Some(t) = self.task(id) else { return };
        if column_of(t.status) == to {
            return;
        }
        self.edit_task(id, EditTask { status: Some(to), ..Default::default() });
    }

    fn delete_task(&mut self, id: &str) {
        let Some(t) = self.task(id) else { return };
        let words = match t.chat {
            Some(_) => t!("board_delete_with_chat", number = t.number, title = t.title),
            None => t!("board_delete_plain", number = t.number, title = t.title),
        };
        self.asking = Some(Ask::Yes { title: t!("board_delete_title").into(), words, yes: t!("board_delete"), then: YesFor::DeleteTask(t.id.clone()) });
    }

    pub(crate) fn task_deleted(&self, id: String) {
        let api = self.api.clone();
        self.act(async move {
            api.delete_task(&id).await?;
            Ok(Loaded::TaskGone(id))
        });
    }
}

pub fn view(s: &Host, p: &Pal, header: El) -> El {
    let find = el()
        .key("board-find")
        .w(240.0)
        .child(input(p, "board-find", t!("board_find"), t!("board_find_placeholder"), &s.board.find, false, |s| &mut s.board.find));
    let header = header.child(find).child(
        button(p, "task-new", t!("board_new"), Variant::Submit, None, true).on_press(|s: &mut Host| s.new_task_form()),
    );
    let body = if !s.board.read {
        el().key("board-reading").px(24.0).py(24.0).child(crate::panels::faint(p, t!("board_reading")))
    } else {
        let mut columns = row().key("board-columns").grow(1.0).min_w(0.0).h_full().gap(12.0).px(16.0).py(16.0);
        for (status, name) in column_list() {
            columns = columns.child(column(s, p, status, name));
        }
        columns
    };
    // The panel is pinned over the stage's right, out of the row's flow, so opening a task leaves the columns as wide.
    let mut stage = row().key("board-stage").w_full().grow(1.0).min_h(0.0).child(body);
    if s.board.new || s.board.open.as_deref().is_some_and(|id| s.task(id).is_some()) {
        stage = stage.child(side(s, p));
    }
    col().key("stage").grow(1.0).min_w(0.0).h_full().fill(p.bg_base).child(header).child(stage)
}

fn column(s: &Host, p: &Pal, status: TaskStatus, name: &str) -> El {
    let mut tasks: Vec<&Task> = s.store.tasks().iter().filter(|t| column_of(t.status) == status && shows(s, t)).collect();
    tasks.sort_by(|a, b| a.position.total_cmp(&b.position).then(b.number.cmp(&a.number)));
    let target = s.board.dragging.is_some() && s.board.drop_on == Some(status);
    let mut list = col().key(format!("column-{}-cards", status.as_str())).w_full().gap(8.0);
    if tasks.is_empty() {
        list = list.child(el().key("column-empty").py(8.0).child(text(t!("board_empty")).font(type_::LABEL).color(p.faint)));
    }
    for t in &tasks {
        list = list.child(card(s, p, t));
    }
    let head = row()
        .key("column-head")
        .w_full()
        .gap(8.0)
        .px(4.0)
        .center_y()
        .child(status_dot(p, status))
        .child(text(name.to_owned()).font(TextStyle::new(13.0, 600.0)).color(p.text))
        .child(text(tasks.len().to_string()).font(type_::LABEL).color(p.faint));
    let boxed = col()
        .key(format!("column-{}", status.as_str()))
        .w(0.0)
        .grow(1.0)
        .min_w(0.0)
        .h_full()
        .gap(8.0)
        .px(8.0).py(8.0)
        .radius(14.0)
        .fill(if target { p.row_active } else { shell::soft(p) })
        .child(head)
        .child(col().key("column-scroll").w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec { stick_bottom: false }).child(list));
    boxed
        .accepts_payload(|_: &Host, d: &DragPayload| d.downcast_ref::<DraggedTask>().is_some())
        .on_payload_hover(move |s: &mut Host, h: &rune::PayloadHover, _: &mut Tx| {
            s.board.drop_on = if h.left() { None } else { Some(status) };
        })
        .on_payload_drop(move |s: &mut Host, d: &DragPayload, _: rune::PointerEvent, _: &mut Tx| {
            if let Some(d) = d.downcast_ref::<DraggedTask>() {
                s.move_task(&d.0.clone(), status);
            }
            s.board.drop_on = None;
        })
}

/// Whether the task's bot is at work on it now.
fn working(s: &Host, t: &Task) -> bool {
    t.status == TaskStatus::InProgress
        && t.chat.as_deref().is_some_and(|c| s.store.chats().iter().any(|x| x.id == c && x.running_turn.is_some()))
}

fn priority_color(p: &Pal, priority: TaskPriority) -> Color {
    match priority {
        TaskPriority::Urgent => shell::hex("#ef4444"),
        TaskPriority::High => shell::hex("#f59e0b"),
        _ => p.muted,
    }
}

fn chip(p: &Pal, key: String, label: &str) -> El {
    el().key(key).px(6.0).py(2.0).radius(6.0).fill(shell::soft(p)).child(text(label.to_owned()).font(type_::LABEL).color(p.muted))
}

fn card(s: &Host, p: &Pal, t: &Task) -> El {
    let open = s.board.open.as_deref() == Some(t.id.as_str());
    let bot = t.bot.as_deref().and_then(|b| s.store.bots().iter().find(|x| x.id == b));
    let mut foot = row().key("card-foot").w_full().gap(6.0).center_y().flex_wrap().child(text(format!("#{}", t.number)).font(type_::LABEL).color(p.faint));
    if matches!(t.priority, TaskPriority::High | TaskPriority::Urgent) {
        foot = foot.child(text(priority_name(t.priority)).font(type_::LABEL).color(priority_color(p, t.priority)));
    }
    if t.status == TaskStatus::WontDo {
        foot = foot.child(text(t!("board_status_wont_do")).font(type_::LABEL).color(p.faint));
    }
    foot = foot.children(crate::board_links::marks(s, p, t));
    if working(s, t) {
        foot = foot.child(text(t!("board_working")).font(type_::LABEL).color(p.muted));
    }
    foot = foot.child(spacer());
    if !t.comments.is_empty() {
        foot = foot.child(text(plural!("board_comments", t.comments.len())).font(type_::LABEL).color(p.faint));
    }
    if let Some(bot) = bot {
        foot = foot.child(shell::avatar(bot, 20.0));
    }
    let id = t.id.clone();
    let (drag, start) = (t.id.clone(), t.id.clone());
    let done = closed(t.status);
    let mut c = col()
        .key(format!("task-{}", t.id))
        .role("button")
        .label(format!("#{} {}", t.number, t.title))
        .w_full()
        .gap(8.0)
        .px(12.0)
        .py(10.0)
        .radius(12.0)
        .fill(p.bg_base)
        .border(1.0, if open { p.border } else { p.border_muted })
        .hover(p.layer2)
        .opacity(if s.board.dragging.as_deref() == Some(t.id.as_str()) { 0.4 } else { 1.0 })
        .child(text(t.title.clone()).font(TextStyle::new(14.0, 500.0)).color(if done { p.muted } else { p.text }).wrap().max_lines(3));
    if !t.labels.is_empty() {
        let mut labels = row().key("card-labels").w_full().gap(4.0).flex_wrap();
        for (i, l) in t.labels.iter().take(3).enumerate() {
            labels = labels.child(chip(p, format!("card-label-{i}"), l));
        }
        if t.labels.len() > 3 {
            labels = labels.child(text(format!("+{}", t.labels.len() - 3)).font(type_::LABEL).color(p.faint));
        }
        c = c.child(labels);
    }
    let summary = snippet(&t.description);
    if !summary.is_empty() && !done {
        c = c.child(text(summary).font(type_::LABEL).color(p.muted).wrap().max_lines(2));
    }
    c.child(foot)
        .on_press(move |s: &mut Host| s.open_task(&id))
        .on_drag_payload(move |_: &Host| Some(DragPayload::new(DraggedTask(drag.clone()))))
        .on_payload_drag_start(move |s: &mut Host, _: &DragPayload, _: &mut Tx| s.board.dragging = Some(start.clone()))
        .on_payload_drag_end(|s: &mut Host, _: rune::PayloadDragOutcome, _: &mut Tx| {
            s.board.dragging = None;
            s.board.drop_on = None;
        })
}

/// A menu of the panel: a field with its name over it in the new-task form, a quiet one beside its name otherwise.
#[allow(clippy::too_many_arguments)]
fn menu(
    p: &Pal,
    key: &'static str,
    label: &str,
    options: &[&str],
    current: &str,
    quiet: bool,
    s: &Host,
    choose: impl Fn(&mut Host, &str) + Clone + 'static,
) -> El {
    let select = Select::new(format!("task-{key}"), options)
        .label(label.to_owned())
        .current(Some(current))
        .appearance(if quiet { SelectAppearance::Inline } else { SelectAppearance::Field })
        .width(if quiet { 220.0 } else { 170.0 })
        .menu_width(220.0)
        .open(s.board.menu == Some(key))
        .on_toggle(move |s: &mut Host| s.board.menu = if s.board.menu == Some(key) { None } else { Some(key) })
        .on_close(|s: &mut Host| s.board.menu = None)
        .on_choose(move |s: &mut Host, chosen: &str, _: &mut Tx| {
            s.board.menu = None;
            choose(s, chosen);
        });
    let mut trigger = None;
    ui::mount(p, |k, layer| trigger = Some(select.build(k, layer)));
    if quiet {
        return el().key(format!("task-{key}-value")).children(trigger);
    }
    labelled(p, &format!("task-{key}-field"), label, None).w(170.0).children(trigger)
}

fn bot_names(s: &Host, keep: Option<&str>) -> Vec<(Option<String>, String)> {
    let me = s.me.as_ref().map(|m| m.id.clone());
    let mut out = vec![(None, no_bot().to_owned())];
    for b in s.store.bots() {
        let usable = b.archived != Some(true) && (b.owner == me || b.owner.is_none() || Some(b.id.as_str()) == keep);
        if usable || Some(b.id.as_str()) == keep {
            out.push((Some(b.id.clone()), b.name.clone()));
        }
    }
    out
}

fn side(s: &Host, p: &Pal) -> El {
    let task = s.board.open.as_deref().and_then(|id| s.task(id));
    let (head, body, foot) = match task {
        Some(t) => (task_head(s, p, t), task_body(s, p, t), Some(comment_box(s, p, t))),
        None => (new_head(p), new_body(s, p), None),
    };
    col().key("task-side")
        .pin(None, Some(0.0), Some(0.0), Some(0.0))
        .w(SIDE_W)
        .fill(p.bg_base)
        .border_sides([0.0, 0.0, 0.0, 1.0], p.border_muted)
        .shadow(0.0, 32.0, Color::BLACK.alpha(0.16))
        // A press on the panel's bare parts stays with it and does not reach the cards it covers.
        .on_press(|_: &mut Host| {})
        .child(head)
        .child(col().key("task-side-scroll").w_full().grow(1.0).min_h(0.0).scroll(ScrollSpec { stick_bottom: false }).child(body))
        .children(foot)
}

fn side_head(key: &'static str, p: &Pal) -> El {
    row().key(key).w_full().h(56.0).px(16.0).gap(6.0).center_y().border_sides([0.0, 0.0, 1.0, 0.0], p.border_muted)
}

fn close_button(p: &Pal) -> El {
    round(p, "task-close", &shell::X, t!("board_close")).on_press(|s: &mut Host| s.close_task())
}

fn new_head(p: &Pal) -> El {
    side_head("task-side-head", p)
        .child(text(t!("board_new")).font(TextStyle::new(15.0, 600.0)).color(p.text).grow(1.0))
        .child(close_button(p))
}

fn new_body(s: &Host, p: &Pal) -> El {
    let b = &s.board;
    let bots = bot_names(s, None);
    let names: Vec<&str> = bots.iter().map(|(_, n)| n.as_str()).collect();
    let priorities: Vec<&str> = priority_list().iter().map(|(_, n)| *n).collect();
    let current_bot = bots.iter().find(|(id, _)| *id == b.bot).map_or(no_bot(), |(_, n)| n.as_str());
    let pick = {
        let bots = bots.clone();
        move |chosen: &str| bots.iter().find(|(_, n)| n == chosen).and_then(|(id, _)| id.clone())
    };
    col().key("task-side-body")
        .w_full()
        .gap(16.0)
        .px(24.0)
        .py(20.0)
        .child(labelled(p, "task-title", t!("board_title"), None).child(input(p, "task-title", t!("board_title"), t!("board_title_example"), &b.title, false, |s| &mut s.board.title)))
        .child(labelled(p, "task-description", t!("board_description"), None).child(input(
            p,
            "task-description",
            t!("board_description"),
            t!("board_description_example"),
            &b.description,
            true,
            |s| &mut s.board.description,
        )))
        .child(
            row()
                .key("task-menus")
                .w_full()
                .gap(12.0)
                .flex_wrap()
                .child(menu(p, "priority", t!("board_priority"), &priorities, priority_name(b.priority), false, s, |s: &mut Host, chosen: &str| {
                    s.board.priority = priority_list().iter().find(|(_, n)| *n == chosen).map_or(TaskPriority::Normal, |(x, _)| *x);
                }))
                .child(menu(p, "bot", t!("board_bot"), &names, current_bot, false, s, move |s: &mut Host, chosen: &str| s.board.bot = pick(chosen))),
        )
        .child(crate::board_links::part_of_field(s, p))
        .child(crate::panels::faint(p, t!("board_give_hint")))
        .child(
            row().key("task-make-row").w_full().child(spacer()).child(
                button(p, "task-make", if b.busy { t!("board_creating") } else { t!("board_create") }, Variant::Submit, None, !b.busy)
                    .on_press(|s: &mut Host| s.create_task()),
            ),
        )
}

/// The panel's top: where the task stands and its number, then a way to the bot's chat, deleting and closing.
fn task_head(s: &Host, p: &Pal, t: &Task) -> El {
    let mut head = side_head("task-side-head", p)
        .child(status_dot(p, t.status))
        .child(text(format!("#{}", t.number)).font(TextStyle::new(14.0, 500.0)).color(p.muted))
        .child(spacer());
    if let Some(chat) = t.chat.clone() {
        let words = if working(s, t) { t!("board_bot_working_open") } else { t!("board_open_work") };
        head = head.child(
            row()
                .key("task-chat")
                .role("button")
                .label(t!("board_open_chat"))
                .h(32.0)
                .px(10.0)
                .gap(6.0)
                .radius(8.0)
                .center_y()
                .hover(shell::soft(p))
                .child(icon(&shell::EXTERNAL_LINK, 16.0).color(p.muted))
                .child(text(words).font(type_::LABEL).color(p.muted))
                .on_press(move |s: &mut Host| s.select(&chat)),
        );
    }
    let gone = t.id.clone();
    head.child(round(p, "task-delete", &shell::TRASH, t!("board_delete_title")).on_press(move |s: &mut Host| s.delete_task(&gone)))
        .child(close_button(p))
}

/// One line of the panel's properties: its name, then its value. The name stays at the first line of a taller value.
fn property(p: &Pal, key: &str, name: &str, value: El) -> El {
    row()
        .key(key.to_owned())
        .w_full()
        .min_h(32.0)
        .gap(8.0)
        .child(row().w(PROPERTY_W).h(32.0).center_y().child(text(name.to_owned()).color(p.muted)))
        .child(row().grow(1.0).min_w(0.0).min_h(32.0).center_y().child(value))
}

/// A person's face where a bot's would be: their initial on a soft circle.
fn person_face(s: &Host, p: &Pal, size: f32) -> El {
    let initial = s.me.as_ref().and_then(|m| m.name.chars().next()).map_or_else(|| "·".to_owned(), |c| c.to_uppercase().collect());
    el().w(size)
        .h(size)
        .radius(size / 2.0)
        .fill(shell::soft(p))
        .center()
        .child(text(initial).font(TextStyle::new(size * 0.45, 600.0)).color(p.text))
}

/// Who wrote something on a task, as a face and a name: a bot, a bot gone since, or the person.
fn author(s: &Host, p: &Pal, bot: Option<&str>, size: f32) -> (El, String) {
    match bot {
        None => (person_face(s, p, size), s.me.as_ref().map_or_else(|| t!("board_you").to_owned(), |m| m.name.clone())),
        Some(id) => match s.store.bots().iter().find(|b| b.id == id) {
            Some(b) => (shell::avatar(b, size), b.name.clone()),
            None => (person_face(s, p, size), t!("board_deleted_bot").to_owned()),
        },
    }
}

fn task_body(s: &Host, p: &Pal, t: &Task) -> El {
    let b = &s.board;
    let title = text_input(&b.title, TextStyle::new(20.0, 600.0))
        .key("task-title-input")
        .label(t!("board_title"))
        .color(p.text)
        .placeholder(t!("board_title_example"), p.faint)
        .on_edit(|s: &mut Host| &mut s.board.title)
        .on_focus_change(|s: &mut Host, focused: bool, _: &mut Tx| {
            if !focused {
                s.save_title();
            }
        });
    let title = el().key("task-title").w_full().px(8.0).py(4.0).radius(8.0).hover(shell::soft(p)).child(auto_grow(title, 1, 6));

    let bots = bot_names(s, t.bot.as_deref());
    let names: Vec<&str> = bots.iter().map(|(_, n)| n.as_str()).collect();
    let current_bot = bots.iter().find(|(id, _)| *id == t.bot).map_or(no_bot(), |(_, n)| n.as_str());
    let pick = {
        let bots = bots.clone();
        move |chosen: &str| bots.iter().find(|(_, n)| n == chosen).and_then(|(id, _)| id.clone())
    };
    let statuses: Vec<&str> = status_list().iter().map(|(_, n)| *n).collect();
    let priorities: Vec<&str> = priority_list().iter().map(|(_, n)| *n).collect();
    let (i1, i2, i3) = (t.id.clone(), t.id.clone(), t.id.clone());
    let (opener_face, opener) = author(s, p, t.created_by_bot.as_deref(), 18.0);
    let properties = col()
        .key("task-properties")
        .w_full()
        .gap(2.0)
        .child(property(p, "task-status-row", t!("board_status"), menu(p, "status", t!("board_status"), &statuses, status_name(t.status), true, s, move |s: &mut Host, chosen: &str| {
            if let Some((x, _)) = status_list().iter().find(|(_, n)| *n == chosen) {
                s.edit_task(&i1, EditTask { status: Some(*x), ..Default::default() });
            }
        })))
        .child(property(p, "task-bot-row", t!("board_bot"), menu(p, "bot", t!("board_bot"), &names, current_bot, true, s, move |s: &mut Host, chosen: &str| {
            let bot = pick(chosen).unwrap_or_default();
            s.edit_task(&i2, EditTask { bot: Some(bot), ..Default::default() });
        })))
        .child(property(p, "task-priority-row", t!("board_priority"), menu(p, "priority", t!("board_priority"), &priorities, priority_name(t.priority), true, s, move |s: &mut Host, chosen: &str| {
            if let Some((x, _)) = priority_list().iter().find(|(_, n)| *n == chosen) {
                s.edit_task(&i3, EditTask { priority: Some(*x), ..Default::default() });
            }
        })))
        .child(property(p, "task-labels-row", t!("board_labels"), labels(s, p, t)))
        .child(property(p, "task-part-of-row", t!("board_part_of"), crate::board_links::part_of(s, p, Some(t))))
        .child(property(p, "task-waits-for-row", t!("board_waits_for"), crate::board_links::waits_for(s, p, t)))
        .child(property(
            p,
            "task-opener-row",
            t!("board_opened_by"),
            row().key("task-opener").gap(8.0).center_y().px(8.0).child(opener_face).child(text(opener).color(p.text)),
        ))
        .child(property(
            p,
            "task-updated-row",
            t!("board_updated"),
            el().key("task-updated").px(8.0).child(text(shell::day_label(t.updated_at, s.now_ms)).color(p.muted)),
        ));

    let mut c = col().key("task-side-body").w_full().gap(24.0).px(24.0).pt(20.0).pb(24.0).child(title).child(properties);
    if t.bot.is_some() && crate::board_links::waits(s, t) {
        c = c.child(text(t!("board_waits_hint")).font(type_::LABEL).color(p.muted).wrap());
    } else if t.bot.is_some() && !closed(t.status) && t.status != TaskStatus::InProgress {
        c = c.child(text(t!("board_start_hint")).font(type_::LABEL).color(p.muted).wrap());
    }
    c.child(description(s, p, t)).children(crate::github_repos::section(p, t)).children(crate::task_checks::own_branch::section(s, p, t)).children(crate::task_checks::section(s, p, t)).child(crate::board_links::parts_section(s, p, t)).child(activity(s, p, t))
}

/// The task's labels as chips with a cross each, then a field where a word and Return adds one.
fn labels(s: &Host, p: &Pal, t: &Task) -> El {
    let mut r = row().key("task-labels").w_full().gap(6.0).px(8.0).center_y().flex_wrap();
    for (i, l) in t.labels.iter().enumerate() {
        let (id, label) = (t.id.clone(), l.clone());
        r = r.child(
            row()
                .key(format!("task-label-{i}"))
                .gap(2.0)
                .pl(6.0)
                .radius(6.0)
                .center_y()
                .fill(shell::soft(p))
                .child(text(l.clone()).font(type_::LABEL).color(p.text))
                .child(
                    el().key("task-label-remove")
                        .role("button")
                        .label(t!("board_remove_label", label = l))
                        .w(20.0)
                        .h(20.0)
                        .radius(6.0)
                        .center()
                        .hover(p.layer2)
                        .child(icon(&shell::X, 12.0).color(p.muted))
                        .on_press(move |s: &mut Host| s.remove_label(&id, &label)),
                ),
        );
    }
    if t.labels.len() < MAX_LABELS {
        r = r.child(
            text_input(&s.board.label, type_::BODY)
                .key("task-label-input")
                .label(t!("board_add_label"))
                .single_line()
                .max_len(40)
                .color(p.text)
                .placeholder(t!("board_add_label"), p.faint)
                .on_edit(|s: &mut Host| &mut s.board.label)
                .on_submit(|s: &mut Host, _| s.add_label())
                .w(140.0),
        );
    }
    r
}

pub(crate) fn small_heading(p: &Pal, words: &str) -> El {
    text(words.to_owned()).font(TextStyle::new(12.0, 500.0)).color(p.muted)
}

/// The description, read as Markdown; the pencil, or a press on an empty one, writes it.
fn description(s: &Host, p: &Pal, t: &Task) -> El {
    let b = &s.board;
    let mut head = row().key("task-description-head").w_full().h(24.0).gap(6.0).center_y().child(small_heading(p, t!("board_description")));
    if !b.writing && !t.description.is_empty() {
        head = head.child(
            el().key("task-description-edit")
                .role("button")
                .label(t!("board_edit_description"))
                .w(24.0)
                .h(24.0)
                .radius(6.0)
                .center()
                .hover(shell::soft(p))
                .child(icon(&shell::PENCIL, 14.0).color(p.muted))
                .on_press(|s: &mut Host| s.write_description()),
        );
    }
    let c = col().key("task-description").w_full().gap(8.0).child(head);
    if b.writing {
        return c
            .child(input(p, "task-description", t!("board_description"), t!("board_description_example"), &b.description, true, |s| {
                &mut s.board.description
            }))
            .child(
                row()
                    .key("task-description-buttons")
                    .w_full()
                    .gap(8.0)
                    .child(spacer())
                    .child(button(p, "task-description-cancel", t!("ui_cancel"), Variant::Ghost, None, true).on_press(|s: &mut Host| s.board.writing = false))
                    .child(button(p, "task-description-save", t!("board_save"), Variant::Submit, None, true).on_press(|s: &mut Host| s.save_description())),
            );
    }
    if t.description.is_empty() {
        return c.child(
            el().key("task-description-add")
                .role("button")
                .label(t!("board_add_description"))
                .w_full()
                .px(8.0)
                .py(6.0)
                .radius(8.0)
                .hover(shell::soft(p))
                .child(text(t!("board_add_description")).color(p.faint))
                .on_press(|s: &mut Host| s.write_description()),
        );
    }
    c.child(el().key("task-description-text").w_full().child(session_view::timeline::markdown_view::<Host>(p, &t.description, 1.0, false)))
}

/// What happened on the task, oldest first as in a conversation: its opening, then every comment.
fn activity(s: &Host, p: &Pal, t: &Task) -> El {
    let (face, who) = author(s, p, t.created_by_bot.as_deref(), 20.0);
    let mut c = col().key("task-activity").w_full().gap(16.0).child(small_heading(p, t!("board_activity"))).child(
        row()
            .key("task-opened")
            .gap(8.0)
            .center_y()
            .child(face)
            .child(text(format!("{} · {}", t!("board_opened_event", who = who), shell::day_label(t.created_at, s.now_ms))).font(type_::LABEL).color(p.muted)),
    );
    for m in &t.comments {
        let (face, who) = if m.github { (el().w(28.0).h(28.0).radius(14.0).center().fill(shell::soft(p)).child(icon(&shell::WEBHOOK, 14.0).color(p.muted)), "GitHub".to_owned()) } else { author(s, p, m.bot.as_deref(), 28.0) };
        let bubble = col()
            .key("comment-bubble")
            .grow(1.0)
            .min_w(0.0)
            .gap(4.0)
            .px(14.0)
            .py(10.0)
            .radius(16.0)
            .child(
                row()
                    .key("comment-head")
                    .gap(8.0)
                    .center_y()
                    .child(text(who).font(TextStyle::new(12.0, 600.0)).color(p.text))
                    .child(text(shell::day_label(m.created_at, s.now_ms)).font(type_::LABEL).color(p.faint)),
            )
            .child(el().key("comment-text").w_full().child(session_view::timeline::markdown_view::<Host>(p, &m.text, 1.0, false)));
        let bubble = if m.bot.is_some() || m.github { bubble.fill(p.layer1).border(1.0, p.border_muted) } else { bubble.fill(shell::soft(p)) };
        c = c.child(row().key(format!("comment-{}", m.id)).w_full().gap(12.0).child(face).child(bubble));
    }
    c
}

/// The field at the panel's foot; written to a task its bot works on, it sends the bot back to the task.
fn comment_box(s: &Host, p: &Pal, t: &Task) -> El {
    let b = &s.board;
    let to_bot = t.bot.is_some() && !closed(t.status);
    let (send, submit) = (t.id.clone(), t.id.clone());
    let field = text_input(&b.comment, type_::BODY)
        .key("task-comment-input")
        .label(t!("board_comment"))
        .color(p.text)
        .placeholder(if to_bot { t!("board_comment_to_bot") } else { t!("board_write_comment") }, p.faint)
        .on_edit(|s: &mut Host| &mut s.board.comment)
        .on_submit(move |s: &mut Host, _| s.send_comment(&submit));
    let ready = !b.busy && !b.comment.text.trim().is_empty();
    let send_button = el()
        .key("task-send")
        .role("button")
        .label(t!("board_send"))
        .w(32.0)
        .h(32.0)
        .radius(16.0)
        .center()
        .fill(if ready { p.text } else { shell::soft(p) })
        .child(icon(&shell::ARROW_UP, 16.0).color(if ready { p.bg_base } else { p.faint }))
        .on_press(move |s: &mut Host| s.send_comment(&send));
    el().key("task-comment-foot").w_full().px(12.0).py(12.0).border_sides([1.0, 0.0, 0.0, 0.0], p.border_muted).child(
        row()
            .key("task-comment-box")
            .w_full()
            .gap(8.0)
            .px(12.0)
            .py(8.0)
            .radius(16.0)
            .fill(p.layer1)
            .center_y()
            .border(1.0, p.border_muted)
            .child(el().grow(1.0).min_w(0.0).child(auto_grow(field, 1, 8)))
            .child(send_button),
    )
}
