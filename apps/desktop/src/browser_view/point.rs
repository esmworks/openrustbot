//! Pointing at a part of the bot's page: after its button is pressed, the next press on the page marks what is there
//! instead of reaching it, and the words written to the bot then are about that part. The server finds the part and
//! follows it as the page scrolls; here it is outlined on the page and named in the box to write to the bot.

use protocol::computer::{BrowserAsk, PagePart};
use rune::tok::type_;
use rune::{Cursor, Drag, El, Icon, Tx, el, icon, row, text};
use session_view::palette::Pal;

use super::{CLOSE, Watched};
use crate::Host;
use crate::text::t;

static POINT: Icon = Icon {
    name: "lb-browser-point",
    view: 24.0,
    body: r#"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round"><path d="M12.586 12.586 19 19"/><path d="M3.688 3.037a.497.497 0 0 0-.651.651l6.5 15.999a.501.501 0 0 0 .947-.062l1.569-6.083a2 2 0 0 1 1.448-1.479l6.124-1.579a.5.5 0 0 0 .063-.947z"/></g>"#,
};

/// The mark's colour, the bot's own hand being violet.
const MARK: &str = "#38bdf8";

/// The button that starts and ends pointing; none on a server that knows nothing of it, nor where the open chat is not
/// the bot's, as there is no box to write to it then.
pub(super) fn toggle(p: &Pal, w: &Watched, mine: bool) -> Option<El> {
    if !mine || !w.view.as_ref().is_some_and(|v| v.points) {
        return None;
    }
    let on = w.pointing;
    Some(
        el().key("point-toggle")
            .role("button")
            .label(if on { t!("browser_point_stop") } else { t!("browser_point") })
            .w(32.0)
            .h(32.0)
            .ml(4.0)
            .radius(6.0)
            .center()
            .fill(if on { crate::shell::hex(MARK).alpha(0.3) } else { rune::Color::TRANSPARENT })
            .hover(rune::Color::WHITE.alpha(0.2))
            .child(icon(&POINT, 16.0).color(p.text))
            .on_press(move |s: &mut Host| s.desk.watched.pointing = !on),
    )
}

/// What lies over the page: the outline of the part pointed at and, while the person points, the layer that takes their
/// press. `scale` turns the page's pixels into the window's points.
pub(super) fn over(w: &Watched, scale: f32) -> Vec<El> {
    let mut out = Vec::new();
    if let Some([x, y, wide, high]) = w.view.as_ref().and_then(|v| v.pointed.as_ref()).map(|p| p.place.map(|n| n * scale)) {
        let mark = crate::shell::hex(MARK);
        out.push(
            el().key("pointed")
                .pin(Some(x - 3.0), Some(y - 3.0), None, None)
                .w(wide + 6.0)
                .h(high + 6.0)
                .radius(6.0)
                .border(2.0, mark)
                .fill(mark.alpha(0.12)),
        );
    }
    if w.pointing {
        out.push(
            el().key("point-layer")
                .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
                .cursor(Cursor::Crosshair)
                .wheel_passes_below()
                .on_drag(move |s: &mut Host, d: &mut Drag, tx: &mut Tx| {
                    if d.phase == rune::Phase::Up {
                        s.browser_ask(BrowserAsk::Point { x: d.x / scale, y: d.y / scale });
                        s.desk.watched.pointing = false;
                        tx.focus("browser-note-input", false);
                    }
                }),
        );
    }
    out
}

/// The part the words in the box are about, with a press to take it back.
pub(super) fn chip(p: &Pal, part: &PagePart) -> El {
    row()
        .key("pointed-chip")
        .h(28.0)
        .pl(10.0)
        .pr(4.0)
        .mr(10.0)
        .gap(4.0)
        .center_y()
        .radius(8.0)
        .fill(crate::shell::hex(MARK).alpha(0.22))
        .child(text(name(part)).font(type_::LABEL).color(p.text).single_line())
        .child(
            el().key("pointed-forget")
                .role("button")
                .label(t!("browser_point_forget"))
                .w(20.0)
                .h(20.0)
                .radius(4.0)
                .center()
                .hover(rune::Color::WHITE.alpha(0.2))
                .child(icon(&CLOSE, 12.0).color(p.muted))
                .on_press(|s: &mut Host| s.browser_ask(BrowserAsk::Unpoint)),
        )
}

/// The part's own words, cut to fit; a part without any is just the marked one.
fn name(part: &PagePart) -> String {
    let words = part.label.trim();
    if words.is_empty() {
        return t!("browser_point_part").into();
    }
    let mut cut: String = words.chars().take(24).collect();
    if words.chars().count() > 24 {
        cut.push('…');
    }
    cut
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_part_is_named_by_its_words_and_one_without_is_the_marked_one() {
        let part = |label: &str| PagePart { what: "button".into(), label: label.into(), place: [0.0; 4] };
        assert_eq!(name(&part("Buy")), "Buy");
        assert_eq!(name(&part(&"a".repeat(40))), format!("{}…", "a".repeat(24)));
        assert_eq!(name(&part(" ")), t!("browser_point_part"));
    }
}
