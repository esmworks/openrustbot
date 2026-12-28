//! A routine's flow: its start, its prompt and its steps as boxes on a canvas in the order they run, joined by the
//! lines a run goes along, each box with how the latest run went there. A press on a box opens it to be written;
//! the + on a line puts a step there.

use protocol::{RoutineRun, RoutineStep, RunStatus, STEP_END, StepKind, StepStatus};
use rune::tok::type_;
use rune::{Color, El, Icon, Shape, TextStyle, canvas, col, el, icon, row, spacer, text};
use rune_kit::{Menu, MenuItem};
use session_view::palette::Pal;

use crate::routine::{FlowMenu, Target};
use crate::text::{plural, t};
use crate::{Host, shell, ui};

/// How wide each box is.
pub const BOX_W: f32 = 288.0;
/// How far down a box's lines meet it: beside its title.
const PORT_Y: f32 = 22.0;
/// Room between two boxes side by side, and around the canvas's edge.
const GAP: f32 = 56.0;
const EDGE: f32 = 24.0;
/// How far apart rows of boxes start; a box, a few lines long, is well under this.
const ROW: f32 = 340.0;
/// The room right of the boxes for the + after the last one.
const AFTER: f32 = 16.0;
/// The zoom steps either side of 100%, each 1.2 times the last: 25% to 200%.
pub const ZOOM_OUT: i32 = -7;
pub const ZOOM_IN: i32 = 3;

pub fn zoom_of(step: i32) -> f32 {
    1.2f32.powi(step.clamp(ZOOM_OUT, ZOOM_IN))
}

type Pt = [f32; 2];

/// Where each box goes, in the order they run: right of the one before, on to a new row when `width` runs out.
pub fn place(count: usize, width: f32) -> Vec<Pt> {
    let mut out: Vec<Pt> = Vec::with_capacity(count);
    for i in 0..count {
        let spot = match out.last() {
            None => [EDGE, EDGE],
            Some(prev) => {
                let right = [prev[0] + BOX_W + GAP, prev[1]];
                if right[0] + BOX_W + EDGE > width && right[0] > EDGE { [EDGE, prev[1] + ROW] } else { right }
            }
        };
        let _ = i;
        out.push(spot);
    }
    out
}

/// How big the canvas must be to hold every box.
pub fn canvas_size(spots: &[Pt]) -> (f32, f32) {
    let w = spots.iter().map(|s| s[0]).fold(0.0, f32::max) + BOX_W + EDGE;
    let h = spots.iter().map(|s| s[1]).fold(0.0, f32::max) + ROW - GAP;
    (w, h)
}

fn cubic(a: Pt, c1: Pt, c2: Pt, b: Pt, out: &mut Vec<Pt>) {
    for i in 1..=20 {
        let t = i as f32 / 20.0;
        let u = 1.0 - t;
        let w = [u * u * u, 3.0 * u * u * t, 3.0 * u * t * t, t * t * t];
        out.push([
            w[0] * a[0] + w[1] * c1[0] + w[2] * c2[0] + w[3] * b[0],
            w[0] * a[1] + w[1] * c1[1] + w[2] * c2[1] + w[3] * b[1],
        ]);
    }
}

/// The line from one box to the next, as points: out of the first's right side into the second's left. When the
/// next box starts left of where the first ends (the next row), it turns down beside the first, runs back along
/// the gap above the second and comes into it from the left, so it does not cross the boxes.
pub fn link(from: Pt, to: Pt) -> (Vec<Pt>, Pt) {
    let a = [from[0] + BOX_W, from[1] + PORT_Y];
    let b = [to[0], to[1] + PORT_Y];
    let mut out = vec![a];
    if b[0] >= a[0] + 16.0 {
        let bend = ((b[0] - a[0]) / 2.0).max(48.0);
        cubic(a, [a[0] + bend, a[1]], [b[0] - bend, b[1]], b, &mut out);
        return (out, [(a[0] + b[0]) / 2.0, (a[1] + b[1]) / 2.0]);
    }
    // A box moved by hand may sit level with or above the one before it: the line then runs over both, kept far
    // enough inside the canvas that its + button is not cut off.
    let lane = if to[1] >= from[1] + ROW / 2.0 { to[1] - GAP / 2.0 } else { (from[1].min(to[1]) - GAP / 2.0).max(14.0) };
    let into = (b[0] - 4.0).clamp(8.0, 32.0);
    cubic(a, [a[0] + 32.0, a[1]], [a[0] + 32.0, lane], [a[0], lane], &mut out);
    out.push([b[0], lane]);
    cubic([b[0], lane], [b[0] - into, lane], [b[0] - into, b[1]], b, &mut out);
    (out, [(a[0] + b[0]) / 2.0, lane])
}

/// The line of a route that jumps ahead. On one row it leaves the top of the first box, runs along a lane above
/// the row and comes down into the top of the box it goes to, so it does not run through the boxes it passes;
/// between rows it goes as [`link`] draws it. `lane` keeps several such lines apart.
pub fn jump(from: Pt, to: Pt, lane: f32) -> (Vec<Pt>, Pt) {
    if (from[1] - to[1]).abs() >= ROW / 2.0 {
        // Between rows: beside the line that goes on to the next row, not on it, so the two can be told apart.
        let a = [from[0] + BOX_W, from[1] + PORT_Y + 8.0];
        let b = [to[0], to[1] + PORT_Y + 8.0];
        let out_x = a[0] + 16.0 + lane * 6.0;
        let y = (to[1] - GAP / 2.0 + 10.0 + lane * 4.0).max(14.0);
        let into = (b[0] - 4.0).clamp(8.0, 24.0);
        let mut points = vec![a];
        cubic(a, [out_x, a[1]], [out_x, a[1]], [out_x, a[1] + 12.0], &mut points);
        points.push([out_x, y - 12.0]);
        cubic([out_x, y - 12.0], [out_x, y], [out_x, y], [out_x - 12.0, y], &mut points);
        points.push([b[0], y]);
        cubic([b[0], y], [b[0] - into, y], [b[0] - into, b[1]], b, &mut points);
        // On the stretch above the next row, just past the bend: on the way down it would sit under the box it leaves.
        let mid = [(out_x - 44.0).max(b[0] + 28.0), y];
        return (points, mid);
    }
    let a = [from[0] + BOX_W - 40.0, from[1]];
    let b = [to[0] + 40.0, to[1]];
    let y = (a[1].min(b[1]) - 10.0 - lane * 8.0).max(4.0);
    (vec![a, [a[0], y], [b[0], y], b], [(a[0] + b[0]) / 2.0, y])
}

/// The line cut into dashes.
fn dashes(points: &[Pt], on: f32, off: f32) -> Vec<Vec<Pt>> {
    let mut out = Vec::new();
    let mut current = Vec::new();
    let (mut drawing, mut left) = (true, on);
    for pair in points.windows(2) {
        let &[mut a, b] = pair else { continue };
        let mut len = ((b[0] - a[0]).powi(2) + (b[1] - a[1]).powi(2)).sqrt();
        while len > 0.0 {
            let step = left.min(len);
            let t = step / len;
            let next = [a[0] + (b[0] - a[0]) * t, a[1] + (b[1] - a[1]) * t];
            if drawing {
                if current.is_empty() {
                    current.push(a);
                }
                current.push(next);
            }
            left -= step;
            len -= step;
            a = next;
            if left <= 0.0 {
                if drawing {
                    out.push(std::mem::take(&mut current));
                }
                drawing = !drawing;
                left = if drawing { on } else { off };
            }
        }
    }
    if current.len() > 1 {
        out.push(current);
    }
    out
}

/// The arrowhead at the line's end, pointing the way it goes in.
fn arrow(points: &[Pt]) -> Vec<Pt> {
    let n = points.len();
    // A line with no points has no end to put a head on.
    let (Some(&a), Some(&b)) = (points.get(n.saturating_sub(2)), points.last()) else { return Vec::new() };
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let len = (dx * dx + dy * dy).sqrt().max(0.001);
    let (ux, uy) = (dx / len, dy / len);
    let back = [b[0] - ux * 7.0, b[1] - uy * 7.0];
    vec![b, [back[0] - uy * 4.0, back[1] + ux * 4.0], [back[0] + uy * 4.0, back[1] - ux * 4.0]]
}

/// How a box's part of the latest run went.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Shown {
    Pending,
    Running,
    Waiting,
    Done,
    Failed,
    Stopped,
    Skipped,
}

pub fn shown_of(s: StepStatus) -> Shown {
    match s {
        StepStatus::Running => Shown::Running,
        StepStatus::Waiting => Shown::Waiting,
        StepStatus::Done => Shown::Done,
        StepStatus::Stopped => Shown::Stopped,
        StepStatus::Skipped => Shown::Skipped,
        StepStatus::Failed | StepStatus::Unknown => Shown::Failed,
    }
}

pub fn run_shown(r: &RoutineRun) -> Shown {
    match r.status {
        RunStatus::Running => Shown::Running,
        RunStatus::Waiting => Shown::Waiting,
        RunStatus::Done => Shown::Done,
        RunStatus::Stopped => Shown::Stopped,
        RunStatus::Skipped => Shown::Skipped,
        RunStatus::Failed | RunStatus::Unknown => Shown::Failed,
    }
}

pub fn shown_words(s: Shown) -> &'static str {
    match s {
        Shown::Pending => t!("routine_flow_shown_pending"),
        Shown::Running => t!("routine_flow_shown_running"),
        Shown::Waiting => t!("routine_steps_status_waiting"),
        Shown::Done => t!("routine_flow_shown_done"),
        Shown::Failed => t!("routine_flow_shown_failed"),
        Shown::Stopped => t!("routine_flow_shown_stopped"),
        Shown::Skipped => t!("routine_flow_shown_skipped"),
    }
}

fn shown_color(p: &Pal, s: Shown) -> Color {
    match s {
        Shown::Running | Shown::Waiting => p.accent,
        Shown::Done => p.success,
        Shown::Failed | Shown::Stopped => p.danger,
        Shown::Pending | Shown::Skipped => p.muted,
    }
}

/// A box's part of a run: how it went, what it gave, why.
#[derive(Clone, Debug)]
pub struct Part {
    pub shown: Shown,
    pub output: Option<String>,
    pub reason: Option<String>,
}

/// The parts of the latest run by box: the prompt first, then each step by its id. A step the run has not reached
/// yet waits while the run goes, and shows nothing once it ended.
pub fn parts(run: Option<&RoutineRun>, steps: &[RoutineStep]) -> Vec<Option<Part>> {
    let Some(run) = run else { return vec![None; steps.len() + 1] };
    let part = |step: Option<&str>| {
        run.steps.iter().find(|s| s.step.as_deref() == step).map(|s| Part {
            shown: shown_of(s.status),
            output: s.output.clone(),
            reason: s.reason.clone(),
        })
    };
    let pending = matches!(run.status, RunStatus::Running | RunStatus::Waiting).then_some(Part { shown: Shown::Pending, output: None, reason: None });
    let mut out = vec![part(None).or_else(|| pending.clone())];
    for s in steps {
        out.push(part(Some(&s.id)).or_else(|| pending.clone()));
    }
    out
}

/// The lines the run went along, as (from, to) box indexes past the start (0 the prompt): on after a step that
/// ended well, where a passed-over step's condition leads, where a failed step's other way leads.
pub fn taken(steps: &[RoutineStep], parts: &[Option<Part>]) -> Vec<(usize, usize)> {
    let mut out = Vec::new();
    let mut at = 0;
    while at < parts.len() {
        let step = (at > 0).then(|| steps.get(at - 1)).flatten();
        let index_of = |id: &str| steps.iter().position(|s| s.id == id).map(|i| i + 1);
        let to = match parts.get(at).and_then(Option::as_ref).map(|p| p.shown) {
            Some(Shown::Done) => match step.and_then(|s| s.next.as_deref()) {
                None => Some(at + 1),
                Some(STEP_END) => None,
                Some(id) => index_of(id),
            },
            Some(Shown::Skipped) => step.and_then(|s| s.when.as_ref()).filter(|w| w.otherwise == protocol::Otherwise::Skip).map(|_| at + 1),
            Some(Shown::Failed) => step.and_then(|s| s.on_error.as_deref()).and_then(index_of),
            Some(Shown::Stopped) => step.and_then(|s| s.on_reject.as_deref()).and_then(index_of),
            _ => None,
        };
        let Some(to) = to.filter(|t| *t < parts.len()) else { break };
        if !parts.get(to).and_then(Option::as_ref).is_some_and(|p| p.shown != Shown::Pending) {
            break;
        }
        out.push((at, to));
        at = to;
    }
    out
}

/// Each kind of box's mark and tint, so kinds tell apart at a glance.
pub fn mark(p: &Pal, kind: Option<StepKind>, start: bool) -> (&'static Icon, Color, Color) {
    if start {
        return (&shell::PLAY, shell::hex("#10b981").alpha(0.15), shell::hex(if p.dark { "#34d399" } else { "#059669" }));
    }
    match kind {
        None => (&shell::SCROLL_TEXT, shell::soft(p), p.text),
        Some(StepKind::Notify) => (&shell::BELL, shell::hex("#14b8a6").alpha(0.15), shell::hex(if p.dark { "#2dd4bf" } else { "#0d9488" })),
        Some(StepKind::Fetch) => (&shell::LINK, shell::hex("#3b82f6").alpha(0.15), shell::hex(if p.dark { "#60a5fa" } else { "#2563eb" })),
        Some(StepKind::Extract) => (&shell::BRACES, shell::hex("#f59e0b").alpha(0.15), shell::hex(if p.dark { "#fbbf24" } else { "#d97706" })),
        Some(StepKind::Wait) => (&shell::CLOCK, shell::hex("#64748b").alpha(0.15), shell::hex(if p.dark { "#94a3b8" } else { "#475569" })),
        Some(StepKind::Approval) => (&shell::SHIELD_CHECK, shell::hex("#f97316").alpha(0.15), shell::hex(if p.dark { "#fb923c" } else { "#ea580c" })),
        Some(StepKind::Command) => (&shell::TERMINAL, shell::hex("#ec4899").alpha(0.15), shell::hex(if p.dark { "#f472b6" } else { "#db2777" })),
        Some(_) => (&shell::BOT, shell::hex("#8b5cf6").alpha(0.15), shell::hex(if p.dark { "#a78bfa" } else { "#7c3aed" })),
    }
}

/// A step's name: its kind, or the bot that does it.
pub fn step_title(s: &Host, step: &RoutineStep) -> String {
    match step.kind {
        StepKind::Agent => match &step.bot {
            Some(id) => {
                let name = s.store.bots().iter().find(|b| &b.id == id).map_or(t!("routine_flow_deleted_bot"), |b| b.name.as_str());
                t!("routine_flow_bot_step_named", name = name)
            }
            None => t!("routine_flow_bot_step").into(),
        },
        StepKind::Notify => t!("routine_flow_notify_step").into(),
        StepKind::Fetch => t!("routine_steps_fetch").into(),
        StepKind::Extract => t!("routine_steps_extract").into(),
        StepKind::Wait => t!("routine_steps_wait").into(),
        StepKind::Approval => t!("routine_steps_approval").into(),
        StepKind::Command => t!("routine_steps_command").into(),
        StepKind::Unknown => t!("routine_flow_unknown_step").into(),
    }
}

/// What a step says in its box.
pub fn step_summary(step: &RoutineStep) -> String {
    match step.kind {
        StepKind::Agent => step.prompt.clone(),
        StepKind::Fetch => step.url.clone(),
        StepKind::Extract => step.fields.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')).collect::<Vec<_>>().join(", "),
        StepKind::Wait if step.on.is_some() => crate::routine_step_more::wait_summary(step),
        StepKind::Wait => plural!("routine_steps_wait_for", step.minutes.unwrap_or(60)),
        StepKind::Approval => step.question.clone(),
        StepKind::Command => step.command.clone(),
        StepKind::Notify | StepKind::Unknown => step.text.clone(),
    }
}

/// The few facts about a step worth seeing without opening it.
pub fn step_tags(steps: &[RoutineStep], i: usize) -> Vec<String> {
    let Some(step) = steps.get(i) else { return Vec::new() };
    let name_of = |id: &str| steps.iter().position(|s| s.id == id).map(|at| t!("routine_flow_step_n", n = at + 1)).unwrap_or_default();
    let mut tags = Vec::new();
    if step.when.is_some() {
        tags.push(t!("routine_flow_tag_when").to_owned());
    }
    if step.kind == StepKind::Notify && step.with_before {
        tags.push(t!("routine_flow_tag_before").to_owned());
    }
    match step.next.as_deref() {
        Some(STEP_END) => tags.push(t!("routine_flow_tag_end").to_owned()),
        Some(id) => tags.push(t!("routine_flow_tag_next", step = name_of(id))),
        None => {}
    }
    if let Some(id) = step.on_error.as_deref() {
        tags.push(t!("routine_flow_tag_error", step = name_of(id)));
    }
    if let Some(id) = step.on_reject.as_deref() {
        tags.push(t!("routine_steps_tag_reject", step = name_of(id)));
    }
    tags
}

/// One box: its mark, title, state and menu over what it says, then what the run shows under it.
#[allow(clippy::too_many_arguments)]
fn card(
    p: &Pal,
    key: String,
    target: Target,
    (mark_icon, tint, ink): (&'static Icon, Color, Color),
    title: String,
    shown: Option<Shown>,
    menu: Option<El>,
    summary: String,
    placeholder: &str,
    note: Option<String>,
    tags: Vec<String>,
    below: Option<El>,
    (spot, at): (String, Pt),
) -> El {
    // The box moves from anywhere on it, its title and words too: they take the press first, so they drag it as well.
    let drag = move |spot: String| move |s: &mut Host, d: &mut rune::Drag, _: &mut rune::Tx| s.drag_box(&spot, at, d);
    let status = shown.map(|st| {
        let color = shown_color(p, st);
        row()
            .key("status")
            .gap(4.0)
            .center_y()
            .child(el().key("dot").w(6.0).h(6.0).radius(3.0).fill(color).opacity(if matches!(st, Shown::Pending | Shown::Skipped) { 0.4 } else { 1.0 }))
            .child(text(shown_words(st)).font(TextStyle::new(11.0, 400.0)).color(color))
    });
    let head = row()
        .key("head")
        .w_full()
        .h(44.0)
        .pl(8.0)
        .pr(12.0)
        .gap(10.0)
        .center_y()
        .child(el().key("mark").w(28.0).h(28.0).radius(8.0).fill(tint).center().child(icon(mark_icon, 16.0).color(ink)))
        .child(
            el().key("title-press")
                .role("button")
                .label(t!("routine_flow_open", title = title))
                .grow(1.0)
                .min_w(0.0)
                .child(text(title.clone()).font(TextStyle::new(14.0, 500.0)).color(p.text).truncate())
                .on_press(move |s: &mut Host| s.open_box(target))
                .on_drag(drag(spot.clone())),
        )
        .children(status)
        .children(menu);
    let words = summary.split('\n').map(str::trim).filter(|l| !l.is_empty()).collect::<Vec<_>>().join("\n");
    let mut body = col()
        .key("body")
        .role("button")
        .label(t!("routine_flow_open", title = title))
        .w_full()
        .px(12.0)
        .pt(2.0)
        .pb(12.0)
        .gap(4.0)
        .child(if words.is_empty() {
            text(placeholder.to_owned()).font(TextStyle::new(13.0, 400.0)).color(p.muted).wrap().max_lines(3)
        } else {
            text(words).font(TextStyle::new(13.0, 400.0)).color(p.text).wrap().max_lines(3)
        })
        .on_press(move |s: &mut Host| s.open_box(target))
        .on_drag(drag(spot.clone()));
    if let Some(note) = note {
        body = body.child(text(note).font(type_::LABEL).color(p.muted).truncate());
    }
    if !tags.is_empty() {
        let mut chips = row().key("tags").gap(4.0).wrap().pt(4.0);
        for (i, t) in tags.into_iter().enumerate() {
            chips = chips.child(
                el().key(format!("tag-{i}")).px(6.0).py(2.0).radius(6.0).fill(shell::soft(p)).child(text(t).font(TextStyle::new(11.0, 500.0)).color(p.muted)),
            );
        }
        body = body.child(chips);
    }
    let running = shown == Some(Shown::Running);
    let failed = matches!(shown, Some(Shown::Failed));
    let port = |k: &str| el().key(k.to_owned()).w(12.0).h(12.0).radius(6.0).fill(p.bg_base).border(1.0, p.border);
    let mut boxed = col()
        .key(key)
        .w(BOX_W)
        .radius(16.0)
        .fill(p.layer1)
        .border(if running { 2.0 } else { 1.0 }, if running { p.accent } else if failed { p.danger } else { p.border })
        .shadow(1.0, 2.0, Color::BLACK.alpha(0.05))
        .on_drag(drag(spot))
        .child(head)
        .child(body)
        .children(below.map(|b| col().key("below").w_full().px(12.0).py(10.0).gap(8.0).border_sides([1.0, 0.0, 0.0, 0.0], p.border_muted).child(b)));
    if target != Target::Start {
        boxed = boxed.child(port("port-in").absolute(-6.0, PORT_Y - 6.0).unmirrored());
    }
    // The words in a box are read their own way; the lines come and go at the same sides.
    boxed.child(port("port-out").absolute(BOX_W - 6.0, PORT_Y - 6.0).unmirrored()).dir(crate::text::direction())
}

/// What the run shows under a step's box: what it gave, or why it failed or was passed over.
fn part_below(p: &Pal, part: Option<&Part>) -> Option<El> {
    let part = part?;
    match part.shown {
        Shown::Done => part.output.as_ref().filter(|o| !o.trim().is_empty()).map(|o| {
            col()
                .key("result")
                .w_full()
                .px(10.0)
                .py(8.0)
                .gap(2.0)
                .radius(10.0)
                .fill(shell::soft(p))
                .child(text(t!("routine_flow_result")).font(TextStyle::new(11.0, 600.0)).color(p.muted))
                .child(text(o.trim().to_owned()).font(TextStyle::new(12.0, 400.0)).color(p.text).wrap().max_lines(4))
        }),
        Shown::Failed | Shown::Stopped => {
            let why = part.reason.clone().unwrap_or_else(|| shown_words(part.shown).to_owned());
            Some(text(why).font(TextStyle::new(12.0, 400.0)).color(p.danger).wrap().max_lines(3))
        }
        Shown::Skipped => part.reason.clone().map(|why| text(why).font(TextStyle::new(12.0, 400.0)).color(p.muted).wrap().max_lines(3)),
        Shown::Waiting => {
            let why = part.reason.clone().unwrap_or_else(|| shown_words(part.shown).to_owned());
            Some(text(why).font(TextStyle::new(12.0, 500.0)).color(p.accent).wrap().max_lines(3))
        }
        _ => None,
    }
}

/// The "…" of a step's box: move it or take it out.
fn step_menu(s: &Host, p: &Pal, i: usize, count: usize) -> El {
    let open = s.routine_page.menu == Some(FlowMenu::Step(i));
    let trigger = el()
        .key(format!("step-menu-{i}"))
        .role("button")
        .label(t!("routine_flow_step_options"))
        .w(28.0)
        .h(28.0)
        .radius(14.0)
        .center()
        .hover(shell::soft(p))
        .child(icon(&shell::ELLIPSIS, 16.0).color(p.muted))
        .on_press(move |s: &mut Host| {
            s.routine_page.menu = if s.routine_page.menu == Some(FlowMenu::Step(i)) { None } else { Some(FlowMenu::Step(i)) };
        });
    let m = Menu::new(format!("step-menu-{i}-list"))
        .label(t!("routine_flow_step_options"))
        .trigger(trigger)
        .open(open)
        .min_width(180.0)
        .on_close(|s: &mut Host| s.routine_page.menu = None)
        .item(MenuItem::new(t!("routine_flow_move_up")).icon(&shell::ARROW_UP).disabled(i == 0).on_select(move |s: &mut Host| s.move_step(i, i - 1)))
        .item(MenuItem::new(t!("routine_flow_move_down")).icon(&shell::ARROW_DOWN).disabled(i + 1 >= count).on_select(move |s: &mut Host| s.move_step(i, i + 1)))
        .item(MenuItem::new(t!("routine_flow_remove")).icon(&shell::TRASH).danger(true).on_select(move |s: &mut Host| s.remove_step(i)));
    let mut built = None;
    ui::mount(p, |k, layer| built = Some(m.build(k, layer)));
    built.unwrap_or_else(el)
}

/// The + that puts a step at `at` (0 first), with its menu of kinds.
fn add_button(s: &Host, p: &Pal, at: usize, spot: Pt) -> El {
    let open = s.routine_page.menu == Some(FlowMenu::Add(at));
    let trigger = el()
        .key(format!("add-{at}"))
        .role("button")
        .label(t!("routine_flow_add_here"))
        .w(24.0)
        .h(24.0)
        .radius(12.0)
        .center()
        .fill(p.bg_base)
        .border(1.0, p.border)
        .hover(p.layer2)
        .child(icon(&shell::PLUS, 14.0).color(p.muted))
        .on_press(move |s: &mut Host| {
            s.routine_page.menu = if s.routine_page.menu == Some(FlowMenu::Add(at)) { None } else { Some(FlowMenu::Add(at)) };
        });
    let full = s.routine_page.steps.len() >= crate::routine::STEPS_MAX;
    let m = Menu::new(format!("add-{at}-list"))
        .label(t!("routine_flow_add_here"))
        .trigger(trigger)
        .open(open)
        .min_width(200.0)
        .on_close(|s: &mut Host| s.routine_page.menu = None)
        .item(MenuItem::new(t!("routine_flow_bot_step")).icon(&shell::BOT).disabled(full).on_select(move |s: &mut Host| s.add_step(at, StepKind::Agent)))
        .item(MenuItem::new(t!("routine_flow_notify_step")).icon(&shell::BELL).disabled(full).on_select(move |s: &mut Host| s.add_step(at, StepKind::Notify)))
        .item(MenuItem::new(t!("routine_steps_fetch")).icon(&shell::LINK).disabled(full).on_select(move |s: &mut Host| s.add_step(at, StepKind::Fetch)))
        .item(MenuItem::new(t!("routine_steps_extract")).icon(&shell::BRACES).disabled(full).on_select(move |s: &mut Host| s.add_step(at, StepKind::Extract)))
        .item(MenuItem::new(t!("routine_steps_wait")).icon(&shell::CLOCK).disabled(full).on_select(move |s: &mut Host| s.add_step(at, StepKind::Wait)))
        .item(MenuItem::new(t!("routine_steps_approval")).icon(&shell::SHIELD_CHECK).disabled(full).on_select(move |s: &mut Host| s.add_step(at, StepKind::Approval)))
        .item(MenuItem::new(t!("routine_steps_command")).icon(&shell::TERMINAL).disabled(full).on_select(move |s: &mut Host| s.add_step(at, StepKind::Command)));
    let mut built = None;
    ui::mount(p, |k, layer| built = Some(m.build(k, layer)));
    el().key(format!("add-at-{at}")).absolute(spot[0] - 12.0, spot[1] - 12.0).child(built.unwrap_or_else(el))
}

/// A word on a route's line.
fn way_label(p: &Pal, key: String, words: &str, color: Color, at: Pt) -> El {
    el().key(key)
        .absolute(at[0] - 28.0, at[1] - 9.0)
        .w(56.0)
        .h(18.0)
        .radius(9.0)
        .center()
        .fill(p.bg_base)
        .child(text(words.to_owned()).font(TextStyle::new(11.0, 500.0)).color(color))
}

/// The canvas, laid out for `width` points on screen at the page's zoom.
pub fn view(s: &Host, p: &Pal, width: f32) -> El {
    let f = &s.routine_page;
    let zoom = zoom_of(f.zoom);
    let steps = &f.steps;
    let run = f.runs.as_ref().and_then(|r| r.first());
    let parts = parts(run, steps);
    // Room is kept right of the boxes for the + after the last one. A box that was dragged sits where it was left.
    let auto = place(steps.len() + 2, (width / zoom - AFTER).max(BOX_W + 2.0 * EDGE));
    let spots = crate::routine_canvas::spots(&auto, &f.layout, steps);
    // A spot for the start, the prompt and each step; a canvas without them has nothing to draw.
    let [start_spot, prompt_spot, step_spots @ ..] = spots.as_slice() else { return el() };
    let (cw, ch) = canvas_size(&spots);
    let notes_w = f.notes.iter().map(|n| (n.note.x + n.note.w) as f32 + EDGE).fold(0.0, f32::max);
    let notes_h = f.notes.iter().map(|n| (n.note.y + n.note.h) as f32 + EDGE).fold(0.0, f32::max);
    // On the whole window the canvas takes at least the room there is.
    let least = if f.full { ((s.flow_room.get().1 - shell::TOP_ROW - 96.0) / zoom).max(0.0) } else { 0.0 };
    let cw = (cw + AFTER).max(notes_w);
    let ch = ch.max(notes_h).max(least);
    let taken = taken(steps, &parts);
    let went = |a: usize, b: usize| taken.contains(&(a, b));

    // The lines, under the boxes.
    let mut shape = Shape::new();
    let mut labels = Vec::new();
    for (k, pair) in spots.windows(2).enumerate() {
        let &[from_spot, to_spot] = pair else { continue };
        let (points, _) = link(from_spot, to_spot);
        // Past the start, the run's way is coloured once it went along it.
        let on = if k == 0 { run.is_some() } else { went(k - 1, k) };
        let color = if on { p.accent } else { p.border };
        shape = shape.stroke(points.clone(), 1.5, color).fill(arrow(&points), color);
    }
    let mut lane = 0.0;
    for (i, step) in steps.iter().enumerate() {
        let from = i + 2;
        let mut ways: Vec<(&str, &str, &str, Color)> = Vec::new();
        if let Some(id) = step.next.as_deref().filter(|n| *n != STEP_END) {
            ways.push((id, "sonra", t!("routine_flow_way_next"), p.muted));
        }
        if let Some(id) = step.on_error.as_deref() {
            ways.push((id, "olmazsa", t!("routine_flow_way_error"), p.danger));
        }
        if let Some(id) = step.on_reject.as_deref() {
            ways.push((id, "reddedilirse", t!("routine_steps_way_reject"), p.danger));
        }
        for (id, words, label, color) in ways {
            let Some(to) = steps.iter().position(|s| s.id == id).map(|j| j + 2) else { continue };
            if to == from + 1 && words == "sonra" {
                continue;
            }
            let (Some(&from_spot), Some(&to_spot)) = (spots.get(from), spots.get(to)) else { continue };
            let (points, mid) = jump(from_spot, to_spot, lane);
            lane += 1.0;
            let on = went(from - 1, to - 1);
            let color = if on && words == "sonra" { p.accent } else { color };
            for dash in dashes(&points, 3.0 * 1.5, 4.0 * 1.5) {
                shape = shape.stroke(dash, 1.5, color);
            }
            shape = shape.fill(arrow(&points), color);
            labels.push(way_label(p, format!("way-{i}-{words}"), label, color, mid));
        }
    }
    let lines = canvas(shape).key("lines").absolute(0.0, 0.0).w(cw).h(ch);

    // The boxes.
    let dirty = f.dirty();
    let schedule = f.saved.as_ref().map_or_else(|| crate::panels::schedule_words(&f.schedule().ok().flatten().unwrap_or(protocol::Schedule::Daily { time: f.time.text.clone() })), |r| crate::panels::schedule_words(&r.schedule));
    let next = match f.saved.as_ref() {
        Some(r) if r.enabled => r.next_run_at.map_or_else(|| t!("routine_flow_no_next_run").to_owned(), |at| t!("routine_flow_next_run", when = crate::routine::when_words(at))),
        Some(_) => t!("routine_flow_off").to_owned(),
        None => t!("routine_flow_unsaved").to_owned(),
    };
    let running = run.is_some_and(|r| r.status == RunStatus::Running);
    let start_below = f.saved.as_ref().map(|r| {
        let id = r.id.clone();
        let live = !dirty && !running;
        let mut c = col().key("run-now-col").w_full().gap(6.0).child(
            row()
                .key("run-now")
                .role("button")
                .label(t!("routine_flow_run_now"))
                .w_full()
                .h(32.0)
                .radius(10.0)
                .gap(6.0)
                .center()
                .fill(shell::soft(p))
                .opacity(if live { 1.0 } else { 0.5 })
                .hover(if live { p.layer2 } else { shell::soft(p) })
                .child(icon(&shell::PLAY, 14.0).color(p.text))
                .child(text(t!("routine_flow_run_now")).font(TextStyle::new(13.0, 500.0)).color(p.text))
                .on_press(move |s: &mut Host| {
                    if live {
                        s.run_routine_now(id.clone());
                    }
                }),
        );
        if dirty {
            c = c.child(text(t!("routine_flow_save_first")).font(type_::LABEL).color(p.muted).wrap());
        }
        c
    });
    let mut boxes = vec![card(
        p,
        "box-start".into(),
        Target::Start,
        mark(p, None, true),
        t!("routine_flow_start").into(),
        run.map(run_shown),
        None,
        capitalized(&schedule),
        "",
        Some(next),
        Vec::new(),
        start_below,
        ("start".to_owned(), *start_spot),
    )
    .absolute(start_spot[0], start_spot[1])];
    let prompt_part = parts.first().and_then(Option::as_ref);
    boxes.push(
        card(
            p,
            "box-prompt".into(),
            Target::Prompt,
            mark(p, None, false),
            t!("routine_flow_what").into(),
            prompt_part.map(|x| x.shown),
            None,
            f.prompt.text.clone(),
            t!("routine_flow_what_blank"),
            None,
            Vec::new(),
            part_below(p, prompt_part),
            ("prompt".to_owned(), *prompt_spot),
        )
        .absolute(prompt_spot[0], prompt_spot[1]),
    );
    let mut keys = vec![("box-start".to_owned(), *start_spot), ("box-prompt".to_owned(), *prompt_spot)];
    for (i, (step, spot)) in steps.iter().zip(step_spots).enumerate() {
        let part = parts.get(i + 1).and_then(Option::as_ref);
        let key = format!("box-{}-{}", step.id, part.map_or("none", |x| shown_words(x.shown)));
        keys.push((key.clone(), *spot));
        boxes.push(
            card(
                p,
                key,
                Target::Step(i),
                mark(p, Some(step.kind), false),
                step_title(s, step),
                part.map(|x| x.shown),
                Some(step_menu(s, p, i, steps.len())),
                step_summary(step),
                t!("routine_flow_step_blank"),
                None,
                step_tags(steps, i),
                part_below(p, part),
                (step.id.clone(), *spot),
            )
            .absolute(spot[0], spot[1]),
        );
    }
    // A + on each line from the prompt on, and one after the last box.
    let mut adds = Vec::new();
    for (k, pair) in spots.windows(2).enumerate().skip(1) {
        let &[from_spot, to_spot] = pair else { continue };
        let (_, mid) = link(from_spot, to_spot);
        adds.push(add_button(s, p, k - 1, mid));
    }
    let last = step_spots.last().unwrap_or(prompt_spot);
    adds.push(add_button(s, p, steps.len(), [last[0] + BOX_W + (EDGE + AFTER) / 2.0, last[1] + PORT_Y]));

    let inner = el()
        .key(format!("flow-inner-{}", f.zoom))
        // The boxes stand where they were dragged, counted from the left.
        .dir(rune::Direction::Ltr)
        .absolute(0.0, 0.0)
        .w(cw)
        .h(ch)
        .origin(0.0, 0.0)
        .scale(zoom)
        .child(lines)
        .children(labels)
        .children(boxes)
        .children(adds)
        .children(crate::routine_canvas::notes(s));
    let viewport = el().key("flow-viewport").w(cw * zoom).h(ch * zoom).clip_soft(0.0).child(inner);
    let written: Vec<protocol::FlowNote> = f.notes.iter().map(|n| n.note.clone()).collect();
    let overview = f.overview.then(|| {
        row()
            .key("flow-overview-row")
            .w_full()
            .px(8.0)
            .pb(8.0)
            .gap(8.0)
            .center_y()
            .child(spacer())
            .child(crate::routine_canvas::overview_hint(p))
            .child(crate::routine_canvas::overview(p, &keys, &written, (cw, ch)))
    });
    col()
        .key("flow")
        .w_full()
        .radius(16.0)
        .border(1.0, p.border_muted)
        .fill(p.bg_base)
        .child(viewport)
        .children(overview)
        .child(toolbar(s, p, ch))
}

fn capitalized(words: &str) -> String {
    let mut c = words.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

/// The canvas's corner bar: zoom out, back to 100%, zoom in, and fit every box on screen.
fn toolbar(s: &Host, p: &Pal, bottom: f32) -> El {
    let f = &s.routine_page;
    let b = |key: &str, label: &str, what: &'static Icon, live: bool| {
        el().key(key.to_owned())
            .role("button")
            .label(label.to_owned())
            .w(28.0)
            .h(28.0)
            .radius(8.0)
            .center()
            .opacity(if live { 1.0 } else { 0.4 })
            .hover(shell::soft(p))
            .child(icon(what, 16.0).color(p.text))
    };
    row()
        .key("flow-bar")
        .px(8.0)
        .pb(8.0)
        .child(
            row()
                .key("flow-bar-inner")
                .gap(2.0)
                .padding(2.0)
                .radius(10.0)
                .center_y()
                .fill(p.layer1)
                .border(1.0, p.border_muted)
                .child(b("zoom-out", t!("routine_flow_zoom_out"), &shell::MINUS, f.zoom > ZOOM_OUT).on_press(|s: &mut Host| {
                    s.routine_page.zoom = (s.routine_page.zoom - 1).max(ZOOM_OUT);
                }))
                .child(
                    el().key("zoom-reset")
                        .role("button")
                        .label(t!("routine_flow_zoom_reset"))
                        .h(28.0)
                        .px(6.0)
                        .radius(8.0)
                        .center()
                        .hover(shell::soft(p))
                        .child(text(t!("routine_flow_zoom_percent", percent = (zoom_of(f.zoom) * 100.0).round())).font(TextStyle::new(12.0, 500.0)).color(p.text))
                        .on_press(|s: &mut Host| s.routine_page.zoom = 0),
                )
                .child(b("zoom-in", t!("routine_flow_zoom_in"), &shell::PLUS, f.zoom < ZOOM_IN).on_press(|s: &mut Host| {
                    s.routine_page.zoom = (s.routine_page.zoom + 1).min(ZOOM_IN);
                }))
                .child(b("zoom-fit", t!("routine_flow_fit"), &shell::SCAN, true).on_press(|s: &mut Host| s.fit_flow()))
                .child(b("flow-arrange", t!("routine_flow_arrange"), &shell::NETWORK, true).on_press(|s: &mut Host| s.arrange_flow()))
                .child(
                    b("flow-note", t!("routine_flow_add_note"), &shell::STICKY_NOTE, f.notes.len() < crate::routine_canvas::NOTES_MAX).on_press(
                        move |s: &mut Host, tx: &mut rune::Tx| {
                            if let Some(id) = s.add_flow_note(bottom) {
                                tx.focus(format!("note-{id}-input"), false);
                            }
                        },
                    ),
                )
                .child(b("flow-map", t!("routine_flow_overview"), &shell::MAP, true).on_press(|s: &mut Host| s.routine_page.overview = !s.routine_page.overview))
                .child(
                    b(
                        "flow-full",
                        if f.full { t!("routine_flow_exit_full") } else { t!("routine_flow_full") },
                        if f.full { &shell::MINIMIZE } else { &shell::MAXIMIZE },
                        true,
                    )
                    .on_press(|s: &mut Host| s.routine_page.full = !s.routine_page.full),
                ),
        )
        .child(spacer())
        .child(
            row()
                .key("flow-bar-right")
                .gap(2.0)
                .padding(2.0)
                .radius(10.0)
                .center_y()
                .fill(p.layer1)
                .border(1.0, p.border_muted)
                .children(f.saved.is_some().then(|| b("flow-rehearse", t!("routine_trial_rehearse"), &shell::FLASK, true).on_press(|s: &mut Host| s.rehearse())))
                .children(f.saved.is_some().then(|| {
                    b("flow-versions", t!("routine_settings_versions"), &shell::HISTORY, true)
                        .on_press(|s: &mut Host| s.open_sheet(crate::routine_settings::Sheet::Versions(None)))
                }))
                .child(
                    b("flow-settings", t!("routine_settings_title"), &shell::SETTINGS_2, true)
                        .on_press(|s: &mut Host| s.open_sheet(crate::routine_settings::Sheet::Settings)),
                ),
        )
}

/// The zoom at which every box of `count` fits a canvas `width` wide and `height` high, at most 100%.
pub fn fit(count: usize, width: f32, height: f32) -> i32 {
    let mut step = 0;
    while step > ZOOM_OUT {
        let zoom = zoom_of(step);
        let (_, ch) = canvas_size(&place(count, (width / zoom - AFTER).max(BOX_W + 2.0 * EDGE)));
        if ch * zoom <= height {
            break;
        }
        step -= 1;
    }
    step
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boxes_go_right_then_on_to_a_new_row() {
        let spots = place(4, 3.0 * BOX_W + 2.0 * GAP + 2.0 * EDGE);
        assert_eq!(spots[0], [EDGE, EDGE]);
        assert_eq!(spots[2], [EDGE + 2.0 * (BOX_W + GAP), EDGE]);
        assert_eq!(spots[3], [EDGE, EDGE + ROW]);
    }

    #[test]
    fn the_run_s_way_follows_its_steps_and_a_failure_s_other_way() {
        let step = |id: &str, on_error: Option<&str>| RoutineStep { id: id.into(), on_error: on_error.map(Into::into), ..Default::default() };
        let steps = vec![step("a", Some("c")), step("b", None), step("c", None)];
        let part = |shown| Some(Part { shown, output: None, reason: None });
        let parts = vec![part(Shown::Done), part(Shown::Failed), part(Shown::Skipped), part(Shown::Done)];
        assert_eq!(taken(&steps, &parts), vec![(0, 1), (1, 3)]);
    }

    #[test]
    fn a_dashed_line_keeps_its_length_in_pieces() {
        let pieces = dashes(&[[0.0, 0.0], [20.0, 0.0]], 3.0, 4.0);
        assert_eq!(pieces.len(), 3);
        assert_eq!(pieces[0], vec![[0.0, 0.0], [3.0, 0.0]]);
    }
}
