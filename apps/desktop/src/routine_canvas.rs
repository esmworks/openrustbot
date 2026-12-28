//! What a routine's flow canvas holds besides its boxes and lines: where each box sits once it was dragged, the
//! notes people write on it, and the overview that shows all of it small. Only the page reads these; the routine's
//! bot and runs never do. They are saved with the routine, as the rest of the page is.

use std::collections::BTreeMap;

use protocol::{FlowNote, FlowPoint, NoteColor, RoutineStep};
use rune::tok::type_;
use rune::{Color, Drag, El, Phase, Shape, TextEdit, TextStyle, Tx, canvas, col, el, icon, row, spacer, text, text_input};
use session_view::palette::Pal;

use crate::routine_flow::{BOX_W, zoom_of};
use crate::text::t;
use crate::{Host, shell};

/// The furthest right or down a box or note may sit, as the server keeps it.
pub const FLOW_MAX: i32 = 20_000;
/// The most notes a canvas holds, and a new note's size.
pub const NOTES_MAX: usize = 30;
const NOTE_NEW: (i32, i32) = (240, 160);
const NOTE_W: (i32, i32) = (160, 480);
const NOTE_H: (i32, i32) = (96, 480);
const NOTE_TEXT_MAX: usize = 2000;
/// How far the pointer moves before a press is a drag, so a click still opens the box.
const DRAG_SLOP: f32 = 4.0;
/// How tall the overview draws a box, and how wide the overview is.
pub const BOX_H: f32 = 180.0;
const OVERVIEW_W: f32 = 200.0;
const OVERVIEW_H: f32 = 128.0;

type Pt = [f32; 2];

/// A note as it is being written.
#[derive(Default, Clone)]
pub struct NoteDraft {
    pub note: FlowNote,
    pub text: TextEdit,
}

impl NoteDraft {
    pub fn of(n: &FlowNote) -> NoteDraft {
        NoteDraft { note: n.clone(), text: TextEdit::new(&n.text) }
    }

    pub fn written(&self) -> FlowNote {
        FlowNote { text: self.text.text.chars().take(NOTE_TEXT_MAX).collect(), ..self.note.clone() }
    }
}

/// What a drag on the canvas moves, and where it was when it began, to put it back if the drag is cancelled.
#[derive(Default, Clone, PartialEq)]
pub enum Dragging {
    #[default]
    None,
    Box { key: String, from: Pt, before: Option<FlowPoint> },
    Note { id: String, from: Pt },
    Resize { id: String, from: (i32, i32) },
}

/// The name a box's spot is kept under: `start`, `prompt`, or the step's id.
pub fn box_key(k: usize, steps: &[RoutineStep]) -> String {
    match k {
        0 => "start".into(),
        1 => "prompt".into(),
        _ => steps.get(k - 2).map(|s| s.id.clone()).unwrap_or_default(),
    }
}

/// Each box's spot: where it was dragged to, or else where it falls in the order they run.
pub fn spots(auto: &[Pt], layout: &BTreeMap<String, FlowPoint>, steps: &[RoutineStep]) -> Vec<Pt> {
    auto.iter().enumerate().map(|(k, a)| layout.get(&box_key(k, steps)).map_or(*a, |p| [p.x as f32, p.y as f32])).collect()
}

/// The layout as saved: only the boxes the routine still has.
pub fn kept_layout(layout: &BTreeMap<String, FlowPoint>, steps: &[RoutineStep]) -> BTreeMap<String, FlowPoint> {
    layout.iter().filter(|(k, _)| *k == "start" || *k == "prompt" || steps.iter().any(|s| &s.id == *k)).map(|(k, p)| (k.clone(), *p)).collect()
}

fn clamp(v: f32) -> i32 {
    (v.round() as i32).clamp(0, FLOW_MAX)
}

/// The colour a note is drawn in.
pub fn note_color(c: NoteColor) -> Color {
    shell::hex(match c {
        NoteColor::Yellow | NoteColor::Unknown => "#facc15",
        NoteColor::Orange => "#fb923c",
        NoteColor::Pink => "#f472b6",
        NoteColor::Blue => "#60a5fa",
        NoteColor::Green => "#4ade80",
        NoteColor::Purple => "#c084fc",
    })
}

fn next_color(c: NoteColor) -> NoteColor {
    match c {
        NoteColor::Yellow | NoteColor::Unknown => NoteColor::Orange,
        NoteColor::Orange => NoteColor::Pink,
        NoteColor::Pink => NoteColor::Blue,
        NoteColor::Blue => NoteColor::Green,
        NoteColor::Green => NoteColor::Purple,
        NoteColor::Purple => NoteColor::Yellow,
    }
}

impl Host {
    /// A box dragged by the pointer: it follows once the pointer moved past the slop, and goes back if the drag
    /// is cancelled.
    pub(crate) fn drag_box(&mut self, key: &str, at: Pt, d: &Drag) {
        let f = &mut self.routine_page;
        let zoom = zoom_of(f.zoom);
        match d.phase {
            Phase::Down => f.dragging = Dragging::Box { key: key.to_owned(), from: at, before: f.layout.get(key).copied() },
            Phase::Move => {
                if let Dragging::Box { key: k, from, .. } = &f.dragging
                    && k == key
                    && d.dx.abs() + d.dy.abs() > DRAG_SLOP
                {
                    let spot = FlowPoint { x: clamp(from[0] + d.dx / zoom), y: clamp(from[1] + d.dy / zoom) };
                    f.layout.insert(key.to_owned(), spot);
                }
            }
            Phase::Up => {
                if let Dragging::Box { key: k, before, .. } = std::mem::take(&mut f.dragging)
                    && d.cancelled()
                {
                    match before {
                        Some(p) => f.layout.insert(k, p),
                        None => f.layout.remove(&k),
                    };
                }
            }
        }
    }

    fn drag_note(&mut self, id: &str, d: &Drag) {
        let f = &mut self.routine_page;
        let zoom = zoom_of(f.zoom);
        let Some(entry) = f.notes.iter_mut().find(|n| n.note.id == id) else { return };
        match d.phase {
            Phase::Down => {
                let n = &entry.note;
                f.dragging = Dragging::Note { id: id.to_owned(), from: [n.x as f32, n.y as f32] };
            }
            Phase::Move | Phase::Up => {
                if let Dragging::Note { id: k, from } = f.dragging.clone()
                    && k == id
                {
                    let (x, y) = if d.cancelled() { (clamp(from[0]), clamp(from[1])) } else { (clamp(from[0] + d.dx / zoom), clamp(from[1] + d.dy / zoom)) };
                    if d.phase == Phase::Up || d.dx.abs() + d.dy.abs() > DRAG_SLOP {
                        entry.note.x = x;
                        entry.note.y = y;
                    }
                }
                if d.phase == Phase::Up {
                    f.dragging = Dragging::None;
                }
            }
        }
    }

    fn resize_note(&mut self, id: &str, d: &Drag) {
        let f = &mut self.routine_page;
        let zoom = zoom_of(f.zoom);
        let Some(entry) = f.notes.iter_mut().find(|n| n.note.id == id) else { return };
        match d.phase {
            Phase::Down => {
                let n = &entry.note;
                f.dragging = Dragging::Resize { id: id.to_owned(), from: (n.w, n.h) };
            }
            Phase::Move | Phase::Up => {
                if let Dragging::Resize { id: k, from } = f.dragging.clone()
                    && k == id
                {
                    let (w, h) = if d.cancelled() { from } else { (from.0 + (d.dx / zoom).round() as i32, from.1 + (d.dy / zoom).round() as i32) };
                    entry.note.w = w.clamp(NOTE_W.0, NOTE_W.1);
                    entry.note.h = h.clamp(NOTE_H.0, NOTE_H.1);
                }
                if d.phase == Phase::Up {
                    f.dragging = Dragging::None;
                }
            }
        }
    }

    /// A new note below what the canvas holds now; its id, so its field can take the keyboard.
    pub(crate) fn add_flow_note(&mut self, below: f32) -> Option<String> {
        let f = &mut self.routine_page;
        if f.notes.len() >= NOTES_MAX {
            return None;
        }
        let id = (1..).map(|n| format!("n{n}")).find(|id| !f.notes.iter().any(|x| &x.note.id == id)).unwrap_or_default();
        let note = FlowNote { id: id.clone(), x: 24, y: clamp(below + 16.0), w: NOTE_NEW.0, h: NOTE_NEW.1, text: String::new(), color: NoteColor::Yellow };
        f.notes.push(NoteDraft::of(&note));
        Some(id)
    }

    fn drop_note(&mut self, id: &str) {
        self.routine_page.notes.retain(|n| n.note.id != id);
    }

    fn color_note(&mut self, id: &str) {
        if let Some(n) = self.routine_page.notes.iter_mut().find(|n| n.note.id == id) {
            n.note.color = next_color(n.note.color);
        }
    }

    /// Every box goes back to where the page lays it out, in the order they run and in rows as wide as the canvas;
    /// nothing is pinned, so boxes added later and a wider or narrower window place them again. The notes stay.
    pub(crate) fn arrange_flow(&mut self) {
        self.routine_page.layout.clear();
    }
}

/// A note's text, by its id; a note that is gone writes into the spare.
fn note_edit(id: String) -> impl for<'a> Fn(&'a mut Host) -> &'a mut TextEdit + 'static {
    move |s: &mut Host| {
        let f = &mut s.routine_page;
        match f.notes.iter_mut().find(|n| n.note.id == id) {
            Some(entry) => &mut entry.text,
            None => &mut f.note_spare,
        }
    }
}

/// The notes, each where it sits: a bar to drag it by, with its colour and a remove button, the words, and a corner
/// to size it by.
pub fn notes(s: &Host) -> Vec<El> {
    let f = &s.routine_page;
    let ink = shell::hex("#1c1917");
    f.notes
        .iter()
        .map(|n| {
            let note = &n.note;
            let color = note_color(note.color);
            let (id, id2, id3, id4) = (note.id.clone(), note.id.clone(), note.id.clone(), note.id.clone());
            let field = text_input(&n.text, TextStyle::new(13.0, 400.0))
                .key(format!("note-{}-input", note.id))
                .label(t!("routine_flow_note"))
                .color(ink)
                .placeholder(t!("routine_flow_note_placeholder"), ink.alpha(0.45))
                // What the server keeps of a note: typing stops there rather than the rest being cut when it is saved.
                .max_len(NOTE_TEXT_MAX)
                .on_edit(note_edit(note.id.clone()));
            let bar = row()
                .key(format!("note-{}-bar", note.id))
                .w_full()
                .h(24.0)
                .px(6.0)
                .gap(2.0)
                .center_y()
                .fill(color.alpha(0.55))
                .child(spacer())
                .child(
                    el().key(format!("note-{}-color", note.id))
                        .role("button")
                        .label(t!("routine_flow_note_color"))
                        .w(20.0)
                        .h(20.0)
                        .radius(6.0)
                        .center()
                        .hover(ink.alpha(0.1))
                        .child(el().w(10.0).h(10.0).radius(5.0).fill(note_color(next_color(note.color))).border(1.0, ink.alpha(0.3)))
                        .on_press(move |s: &mut Host| s.color_note(&id)),
                )
                .child(
                    el().key(format!("note-{}-remove", note.id))
                        .role("button")
                        .label(t!("routine_flow_note_remove"))
                        .w(20.0)
                        .h(20.0)
                        .radius(6.0)
                        .center()
                        .hover(ink.alpha(0.1))
                        .child(icon(&shell::X, 12.0).color(ink))
                        .on_press(move |s: &mut Host| s.drop_note(&id2)),
                )
                .on_drag(move |s: &mut Host, d: &mut Drag, _: &mut Tx| s.drag_note(&id3, d));
            let corner = el()
                .key(format!("note-{}-size", note.id))
                .role("button")
                .label(t!("routine_flow_note_size"))
                .absolute((note.w - 14) as f32, (note.h - 14) as f32)
                .unmirrored()
                .w(14.0)
                .h(14.0)
                .child(canvas(Shape::new().stroke(vec![[3.0, 12.0], [12.0, 3.0]], 1.2, ink.alpha(0.5)).stroke(vec![[8.0, 12.0], [12.0, 8.0]], 1.2, ink.alpha(0.5))).w(14.0).h(14.0))
                .on_drag(move |s: &mut Host, d: &mut Drag, _: &mut Tx| s.resize_note(&id4, d));
            el().key(format!("note-{}", note.id))
                .absolute(note.x as f32, note.y as f32)
                .w(note.w as f32)
                .h(note.h as f32)
                .radius(10.0)
                .clip_soft(10.0)
                .fill(color.alpha(0.92))
                .child(col().w_full().h_full().child(bar).child(el().w_full().grow(1.0).min_h(0.0).px(10.0).py(8.0).child(field.grow(1.0))))
                .child(corner)
        })
        .collect()
}

/// The whole canvas drawn small: each box and note as a block. A press there brings the nearest box into view.
pub fn overview(p: &Pal, boxes: &[(String, Pt)], notes: &[FlowNote], size: (f32, f32)) -> El {
    let scale = (OVERVIEW_W / size.0.max(1.0)).min(OVERVIEW_H / size.1.max(1.0));
    let mut shape = Shape::new();
    for n in notes {
        let (x, y, w, h) = (n.x as f32 * scale, n.y as f32 * scale, n.w as f32 * scale, n.h as f32 * scale);
        shape = shape.fill(vec![[x, y], [x + w, y], [x + w, y + h], [x, y + h]], note_color(n.color).alpha(0.7));
    }
    for (_, at) in boxes {
        let (x, y, w, h) = (at[0] * scale, at[1] * scale, BOX_W * scale, BOX_H * scale);
        shape = shape.fill(vec![[x, y], [x + w, y], [x + w, y + h], [x, y + h]], p.text.alpha(0.35));
    }
    let keys: Vec<(String, Pt)> = boxes.to_vec();
    col()
        .key("flow-overview")
        .role("button")
        .label(t!("routine_flow_overview"))
        .padding(6.0)
        .radius(10.0)
        .fill(p.layer1)
        .border(1.0, p.border_muted)
        .dir(rune::Direction::Ltr)
        .child(canvas(shape).key("flow-overview-map").w(size.0 * scale).h(size.1 * scale))
        .on_drag(move |_: &mut Host, d: &mut Drag, tx: &mut Tx| {
            if d.phase != Phase::Down {
                return;
            }
            let at = [(d.x - 6.0) / scale, (d.y - 6.0) / scale];
            let near = keys.iter().min_by(|a, b| {
                let da = (a.1[0] + BOX_W / 2.0 - at[0]).powi(2) + (a.1[1] + BOX_H / 2.0 - at[1]).powi(2);
                let db = (b.1[0] + BOX_W / 2.0 - at[0]).powi(2) + (b.1[1] + BOX_H / 2.0 - at[1]).powi(2);
                da.total_cmp(&db)
            });
            if let Some((key, _)) = near {
                tx.scroll_into_view(key.clone());
            }
        })
}

/// A line of the overview's hint under it.
pub fn overview_hint(p: &Pal) -> El {
    text(t!("routine_flow_overview_hint")).font(type_::LABEL).color(p.muted)
}
