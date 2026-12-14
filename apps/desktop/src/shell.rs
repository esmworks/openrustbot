//! The window in three columns, so a bot is found by its face and its last words, talked to in the middle and
//! looked after on the right without leaving the chat: on the left the bots by group, each with its face, its last
//! words and when; in the middle the chat under a header that names the bot and holds its other chats; on the right
//! the bot's panel (what it is for, then its activity or its library: `panel`).
//!
//! The list is 340 points wide and the panel 360, which leaves a chat of up to 860 a readable line on a laptop
//! screen. The icons are Lucide's (ISC) and the "chat" face is open-bot-avatar's (MIT): see
//! `THIRD_PARTY_NOTICES.md`. Faces are drawn flat: an outline in a 100 by 100 box with two pill eyes.

use crate::places::{DropAt, Dragged, PRIVATE, Spot};
use crate::spaces::Side;
use crate::text::t;
use crate::{Host, group, panels, ui};
use protocol::{Author, Bot, Chat, ChatMessage};
use rune::tok::type_;
use rune::{
    Align, Color, DragPayload, El, Icon, PointerEvent, ScrollSpec, TextEdit, TextStyle, Tx, col, el, icon, row, spacer, text,
    text_input,
};
use session_view::dock::{Variant, button};
use session_view::palette::Pal;
use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

mod lively;
mod panel;
pub use lively::{Doing, follow_pointer, lively};
pub use panel::right_panel;

pub const PANEL_W: f32 = 360.0;

fn style(size: f32, weight: f32) -> TextStyle {
    TextStyle::new(size, weight)
}

pub(crate) fn hex(s: &str) -> Color {
    rune::color::hex(s).unwrap_or(Color::WHITE)
}

/// Near-black greys and the green accent laid over the timeline's own colours, so the chat, the composer and the
/// columns beside them read as one surface.
pub fn register_theme() {
    static DONE: OnceLock<()> = OnceLock::new();
    // One theme for each accent tone; the person's choice says which is drawn.
    DONE.get_or_init(|| for tone in crate::accent::Accent::ALL {
        let (fill, on_dark, on_light) = tone.colors();
        let c = |l: f32| rune::oklch(l, 0.0, 0.0).hex();
        let a = |l: f32, alpha: f32| rune::oklch(l, 0.0, 0.0).alpha(alpha).hex();
        let map = |pairs: Vec<(&str, String)>| {
            pairs.into_iter().map(|(k, v)| (k.to_owned(), serde_json::Value::String(v))).collect()
        };
        let dark = map(vec![
            ("background-bg-deep", c(0.11)),
            ("background-bg-base", c(0.13)),
            ("background-bg-layer-01", c(0.18)),
            ("background-bg-layer-02", c(0.2)),
            ("background-bg-layer-03", c(0.22)),
            ("background-bg-layer-04", c(0.24)),
            ("background-bg-contrast", c(0.24)),
            ("border-border-base", a(1.0, 0.09)),
            ("border-border-muted", a(1.0, 0.07)),
            ("border-border-strong", a(1.0, 0.16)),
            ("text-text-base", c(0.95)),
            ("text-text-muted", c(0.65)),
            ("text-text-faint", c(0.52)),
            ("icon-icon-base", c(0.95)),
            ("icon-icon-muted", c(0.65)),
            ("icon-icon-faint", c(0.52)),
            ("background-bg-accent", fill.into()),
            ("text-text-accent", on_dark.into()),
        ]);
        let light = map(vec![
            ("background-bg-deep", c(0.97)),
            ("background-bg-base", c(0.985)),
            ("background-bg-layer-01", c(1.0)),
            ("background-bg-layer-02", c(0.97)),
            ("background-bg-layer-03", c(0.955)),
            ("background-bg-layer-04", c(0.94)),
            ("border-border-base", c(0.91)),
            ("text-text-base", c(0.18)),
            ("text-text-muted", c(0.5)),
            ("background-bg-accent", fill.into()),
            ("text-text-accent", on_light.into()),
        ]);
        let id = tone.theme();
        session_view::themes::register(&id, &id, [light, dark]);
    });
}

// ---------------------------------------------------------------------------------------------------------------
// Icons and faces

/// A Lucide icon: its outline drawn with Lucide's stroke.
macro_rules! lucide {
    ($name:ident, $id:literal, $body:literal) => {
        pub static $name: Icon = Icon {
            name: $id,
            view: 24.0,
            body: concat!(
                r#"<g fill="none" stroke="currentColor" stroke-width="2" stroke-linecap="round" stroke-linejoin="round">"#,
                $body,
                "</g>"
            ),
        };
    };
}

lucide!(SEARCH, "lb-search", r#"<path d="m21 21-4.34-4.34"/><circle cx="11" cy="11" r="8"/>"#);
lucide!(
    SETTINGS,
    "lb-settings",
    r#"<path d="M9.671 4.136a2.34 2.34 0 0 1 4.659 0 2.34 2.34 0 0 0 3.319 1.915 2.34 2.34 0 0 1 2.33 4.033 2.34 2.34 0 0 0 0 3.831 2.34 2.34 0 0 1-2.33 4.033 2.34 2.34 0 0 0-3.319 1.915 2.34 2.34 0 0 1-4.659 0 2.34 2.34 0 0 0-3.32-1.915 2.34 2.34 0 0 1-2.33-4.033 2.34 2.34 0 0 0 0-3.831A2.34 2.34 0 0 1 6.35 6.051a2.34 2.34 0 0 0 3.319-1.915"/><circle cx="12" cy="12" r="3"/>"#
);
lucide!(
    TRIANGLE_ALERT,
    "lb-triangle-alert",
    r#"<path d="m21.73 18-8-14a2 2 0 0 0-3.48 0l-8 14A2 2 0 0 0 4 21h16a2 2 0 0 0 1.73-3"/><path d="M12 9v4"/><path d="M12 17h.01"/>"#
);
lucide!(PLUS, "lb-plus", r#"<path d="M5 12h14"/><path d="M12 5v14"/>"#);
lucide!(PANEL_RIGHT, "lb-panel-right", r#"<rect width="18" height="18" x="3" y="3" rx="2"/><path d="M15 3v18"/>"#);
lucide!(
    PLAY,
    "lb-play",
    r#"<path d="M5 5a2 2 0 0 1 3.008-1.728l11.997 6.998a2 2 0 0 1 .003 3.458l-12 7A2 2 0 0 1 5 19z"/>"#
);
lucide!(CHEVRON_DOWN, "lb-chevron-down", r#"<path d="m6 9 6 6 6-6"/>"#);
lucide!(CHEVRONS_UP_DOWN, "lb-chevrons-up-down", r#"<path d="m7 15 5 5 5-5"/><path d="m7 9 5-5 5 5"/>"#);
lucide!(
    PENCIL,
    "lb-pencil",
    r#"<path d="M21.174 6.812a1 1 0 0 0-3.986-3.987L3.842 16.174a2 2 0 0 0-.5.83l-1.321 4.352a.5.5 0 0 0 .623.622l4.353-1.32a2 2 0 0 0 .83-.497z"/><path d="m15 5 4 4"/>"#
);
lucide!(
    PEN_LINE,
    "lb-pen-line",
    r#"<path d="M13 21h8"/><path d="M21.174 6.812a1 1 0 0 0-3.986-3.987L3.842 16.174a2 2 0 0 0-.5.83l-1.321 4.352a.5.5 0 0 0 .623.622l4.353-1.32a2 2 0 0 0 .83-.497z"/>"#
);
lucide!(
    FILE,
    "lb-file",
    r#"<path d="M6 22a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h8a2.4 2.4 0 0 1 1.704.706l3.588 3.588A2.4 2.4 0 0 1 20 8v12a2 2 0 0 1-2 2z"/><path d="M14 2v5a1 1 0 0 0 1 1h5"/>"#
);
lucide!(
    DOWNLOAD,
    "lb-download",
    r#"<path d="M12 15V3"/><path d="M21 15v4a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2v-4"/><path d="m7 10 5 5 5-5"/>"#
);
lucide!(CHECK, "lb-check", r#"<path d="M20 6 9 17l-5-5"/>"#);
// The buttons under a message.
lucide!(
    FILE_CODE,
    "lb-file-code",
    r#"<path d="M6 22a2 2 0 0 1-2-2V4a2 2 0 0 1 2-2h8a2.4 2.4 0 0 1 1.704.706l3.588 3.588A2.4 2.4 0 0 1 20 8v12a2 2 0 0 1-2 2z"/><path d="M14 2v5a1 1 0 0 0 1 1h5"/><path d="M10 12.5 8 15l2 2.5"/><path d="m14 12.5 2 2.5-2 2.5"/>"#
);
lucide!(
    VOLUME,
    "lb-volume-2",
    r#"<path d="M11 4.702a.705.705 0 0 0-1.203-.498L6.413 7.587A1.4 1.4 0 0 1 5.416 8H3a1 1 0 0 0-1 1v6a1 1 0 0 0 1 1h2.416a1.4 1.4 0 0 1 .997.413l3.383 3.384A.705.705 0 0 0 11 19.298z"/><path d="M16 9a5 5 0 0 1 0 6"/><path d="M19.364 18.364a9 9 0 0 0 0-12.728"/>"#
);
lucide!(SQUARE, "lb-square", r#"<rect width="18" height="18" x="3" y="3" rx="2"/>"#);
lucide!(
    SMILE_PLUS,
    "lb-smile-plus",
    r#"<path d="M13.267 2.08a10 10 0 108.653 8.653"/><path d="M15 10V9"/><path d="M16 5h6"/><path d="M16.472 15a6 6 0 01-8.943 0"/><path d="M19 2v6"/><path d="M9 10V9"/>"#
);
lucide!(REPLY, "lb-reply", r#"<path d="M20 18v-2a4 4 0 0 0-4-4H4"/><path d="m9 17-5-5 5-5"/>"#);
lucide!(GIT_BRANCH, "lb-git-branch", r#"<path d="M15 6a9 9 0 0 0-9 9V3"/><circle cx="18" cy="6" r="3"/><circle cx="6" cy="18" r="3"/>"#);
lucide!(HISTORY, "lb-history", r#"<path d="M3 12a9 9 0 1 0 9-9 9.75 9.75 0 0 0-6.74 2.74L3 8"/><path d="M3 3v5h5"/><path d="M12 7v5l4 2"/>"#);
lucide!(CLOCK, "lb-clock", r#"<circle cx="12" cy="12" r="10"/><path d="M12 6v6l4 2"/>"#);
lucide!(MONITOR, "lb-monitor", r#"<rect width="20" height="14" x="2" y="3" rx="2"/><path d="M8 21h8"/><path d="M12 17v4"/>"#);
lucide!(
    SERVER,
    "lb-server",
    r#"<rect width="20" height="8" x="2" y="2" rx="2" ry="2"/><rect width="20" height="8" x="2" y="14" rx="2" ry="2"/><path d="M6 6h.01"/><path d="M6 18h.01"/>"#
);
lucide!(
    SQUARE_PEN,
    "lb-square-pen",
    r#"<path d="M12 3H5a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h14a2 2 0 0 0 2-2v-7"/><path d="M18.375 2.625a1 1 0 0 1 3 3l-9.013 9.014a2 2 0 0 1-.853.505l-2.873.84a.5.5 0 0 1-.62-.62l.84-2.873a2 2 0 0 1 .506-.852z"/>"#
);

lucide!(CHART, "lb-chart-column", r#"<path d="M3 3v16a2 2 0 0 0 2 2h16"/><path d="M18 17V9"/><path d="M13 17V5"/><path d="M8 17v-3"/>"#);
lucide!(MESSAGE_CIRCLE, "lb-message-circle", r#"<path d="M7.9 20A9 9 0 1 0 4 16.1L2 22Z"/>"#);
lucide!(USER_ROUND, "lb-user-round", r#"<circle cx="12" cy="8" r="5"/><path d="M20 21a8 8 0 0 0-16 0"/>"#);
lucide!(
    SLIDERS,
    "lb-sliders-horizontal",
    r#"<path d="M10 5H3"/><path d="M12 19H3"/><path d="M14 3v4"/><path d="M16 17v4"/><path d="M21 12h-9"/><path d="M21 19h-5"/><path d="M21 5h-7"/><path d="M8 10v4"/><path d="M8 12H3"/>"#
);
lucide!(
    CPU,
    "lb-cpu",
    r#"<path d="M12 20v2"/><path d="M12 2v2"/><path d="M17 20v2"/><path d="M17 2v2"/><path d="M2 12h2"/><path d="M2 17h2"/><path d="M2 7h2"/><path d="M20 12h2"/><path d="M20 17h2"/><path d="M20 7h2"/><path d="M7 20v2"/><path d="M7 2v2"/><rect x="4" y="4" width="16" height="16" rx="2"/><rect x="8" y="8" width="8" height="8" rx="1"/>"#
);
lucide!(
    BRAIN,
    "lb-brain",
    r#"<path d="M12 18V5"/><path d="M15 13a4.17 4.17 0 01-3-4 4.17 4.17 0 01-3 4"/><path d="M17.707 6.294A3 3 0 1012 5a3 3 0 10-5.707 1.294"/><path d="M17.996 5.125a4 4 0 012.526 5.77"/><path d="M18 18a4 4 0 002-7.465"/><path d="M19.967 17.482a4 4 0 11-7.967.517 4 4 0 11-7.967-.517"/><path d="M6 18a4 4 0 01-2-7.465"/><path d="M6.004 5.125a4 4 0 00-2.526 5.77"/>"#
);
lucide!(
    FOLDER,
    "lb-folder",
    r#"<path d="M20 20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.9a2 2 0 0 1-1.69-.9L9.6 3.9A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2Z"/>"#
);
lucide!(
    USERS,
    "lb-users",
    r#"<path d="M16 21v-2a4 4 0 0 0-4-4H6a4 4 0 0 0-4 4v2"/><path d="M16 3.128a4 4 0 0 1 0 7.744"/><path d="M22 21v-2a4 4 0 0 0-3-3.87"/><circle cx="9" cy="7" r="4"/>"#
);
lucide!(
    LINK,
    "lb-link-2",
    r#"<path d="M9 17H7A5 5 0 0 1 7 7h2"/><path d="M15 7h2a5 5 0 1 1 0 10h-2"/><line x1="8" x2="16" y1="12" y2="12"/>"#
);
lucide!(
    PLUG,
    "lb-plug",
    r#"<path d="M12 22v-5"/><path d="M9 8V2"/><path d="M15 8V2"/><path d="M18 8v5a4 4 0 0 1-4 4h-4a4 4 0 0 1-4-4V8Z"/>"#
);
lucide!(
    KEY_ROUND,
    "lb-key-round",
    r#"<path d="M2.586 17.414A2 2 0 0 0 2 18.828V21a1 1 0 0 0 1 1h3a1 1 0 0 0 1-1v-1a1 1 0 0 1 1-1h1a1 1 0 0 0 1-1v-1a1 1 0 0 1 1-1h.172a2 2 0 0 0 1.414-.586l.814-.814a6.5 6.5 0 1 0-4-4z"/><circle cx="16.5" cy="7.5" r=".5" fill="currentColor"/>"#
);
lucide!(
    BELL_OFF,
    "lb-bell-off",
    r#"<path d="M10.268 21a2 2 0 0 0 3.464 0"/><path d="M17 17H4a1 1 0 0 1-.74-1.673C4.59 13.956 6 12.499 6 8a6 6 0 0 1 .258-1.742"/><path d="m2 2 20 20"/><path d="M8.668 3.01A6 6 0 0 1 18 8c0 2.687.77 4.653 1.707 6.05"/>"#
);
lucide!(INFO, "lb-info", r#"<circle cx="12" cy="12" r="10"/><path d="M12 16v-4"/><path d="M12 8h.01"/>"#);
lucide!(CHEVRON_LEFT, "lb-chevron-left", r#"<path d="m15 18-6-6 6-6"/>"#);
lucide!(CHEVRON_RIGHT, "lb-chevron-right", r#"<path d="m9 18 6-6-6-6"/>"#);
lucide!(ROTATE_CW, "lb-rotate-cw", r#"<path d="M21 12a9 9 0 1 1-9-9c2.52 0 4.93 1 6.74 2.74L21 8"/><path d="M21 3v5h-5"/>"#);
lucide!(
    EXTERNAL_LINK,
    "lb-external-link",
    r#"<path d="M15 3h6v6"/><path d="M10 14 21 3"/><path d="M18 13v6a2 2 0 0 1-2 2H5a2 2 0 0 1-2-2V8a2 2 0 0 1 2-2h6"/>"#
);
lucide!(
    PIN,
    "lb-pin",
    r#"<path d="M12 17v5"/><path d="M9 10.76a2 2 0 0 1-1.11 1.79l-1.78.9A2 2 0 0 0 5 15.24V16a1 1 0 0 0 1 1h12a1 1 0 0 0 1-1v-.76a2 2 0 0 0-1.11-1.79l-1.78-.9A2 2 0 0 1 15 10.76V7a1 1 0 0 1 1-1 2 2 0 0 0 0-4H8a2 2 0 0 0 0 4 1 1 0 0 1 1 1z"/>"#
);
lucide!(
    PAUSE,
    "lb-pause",
    r#"<rect x="14" y="3" width="5" height="18" rx="1"/><rect x="5" y="3" width="5" height="18" rx="1"/>"#
);
lucide!(
    PIN_OFF,
    "lb-pin-off",
    r#"<path d="M12 17v5"/><path d="M15 9.34V7a1 1 0 0 1 1-1 2 2 0 0 0 0-4H7.89"/><path d="m2 2 20 20"/><path d="M9 9v1.76a2 2 0 0 1-1.11 1.79l-1.78.9A2 2 0 0 0 5 15.24V16a1 1 0 0 0 1 1h11"/>"#
);
lucide!(
    SUN,
    "lb-sun",
    r#"<circle cx="12" cy="12" r="4"/><path d="M12 2v2"/><path d="M12 20v2"/><path d="m4.93 4.93 1.41 1.41"/><path d="m17.66 17.66 1.41 1.41"/><path d="M2 12h2"/><path d="M20 12h2"/><path d="m6.34 17.66-1.41 1.41"/><path d="m19.07 4.93-1.41 1.41"/>"#
);
lucide!(
    LIST_TODO,
    "lb-list-todo",
    r#"<path d="M13 5h8"/><path d="M13 12h8"/><path d="M13 19h8"/><path d="m3 17 2 2 4-4"/><rect x="3" y="4" width="6" height="6" rx="1"/>"#
);
lucide!(
    LAYOUT_GRID,
    "lb-layout-grid",
    r#"<rect width="7" height="7" x="3" y="3" rx="1"/><rect width="7" height="7" x="14" y="3" rx="1"/><rect width="7" height="7" x="14" y="14" rx="1"/><rect width="7" height="7" x="3" y="14" rx="1"/>"#
);
lucide!(
    COMPASS,
    "lb-compass",
    r#"<circle cx="12" cy="12" r="10"/><path d="m16.24 7.76-1.804 5.411a2 2 0 0 1-1.265 1.265L7.76 16.24l1.804-5.411a2 2 0 0 1 1.265-1.265z"/>"#
);
lucide!(
    ARCHIVE,
    "lb-archive",
    r#"<rect width="20" height="5" x="2" y="3" rx="1"/><path d="M4 8v11a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V8"/><path d="M10 12h4"/>"#
);
lucide!(
    FOLDER_INPUT,
    "lb-folder-input",
    r#"<path d="M2 9V5a2 2 0 0 1 2-2h3.9a2 2 0 0 1 1.69.9l.81 1.2a2 2 0 0 0 1.67.9H20a2 2 0 0 1 2 2v10a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2v-1"/><path d="M2 13h10"/><path d="m9 16 3-3-3-3"/>"#
);
lucide!(
    FOLDER_PLUS,
    "lb-folder-plus",
    r#"<path d="M12 10v6"/><path d="M9 13h6"/><path d="M20 20a2 2 0 0 0 2-2V8a2 2 0 0 0-2-2h-7.9a2 2 0 0 1-1.69-.9L9.6 3.9A2 2 0 0 0 7.93 3H4a2 2 0 0 0-2 2v13a2 2 0 0 0 2 2Z"/>"#
);
lucide!(
    MESSAGE_SQUARE_PLUS,
    "lb-message-square-plus",
    r#"<path d="M22 17a2 2 0 0 1-2 2H6.828a2 2 0 0 0-1.414.586l-2.202 2.202A.71.71 0 0 1 2 21.286V5a2 2 0 0 1 2-2h16a2 2 0 0 1 2 2z"/><path d="M12 8v6"/><path d="M9 11h6"/>"#
);
lucide!(
    MESSAGE_SQUARE_TEXT,
    "lb-message-square-text",
    r#"<path d="M22 17a2 2 0 0 1-2 2H6.828a2 2 0 0 0-1.414.586l-2.202 2.202A.71.71 0 0 1 2 21.286V5a2 2 0 0 1 2-2h16a2 2 0 0 1 2 2z"/><path d="M7 11h10"/><path d="M7 15h6"/><path d="M7 7h8"/>"#
);
lucide!(
    MAIL_OPEN,
    "lb-mail-open",
    r#"<path d="M21.2 8.4c.5.38.8.97.8 1.6v10a2 2 0 0 1-2 2H4a2 2 0 0 1-2-2V10a2 2 0 0 1 .8-1.6l8-6a2 2 0 0 1 2.4 0l8 6Z"/><path d="m22 10-8.97 5.7a1.94 1.94 0 0 1-2.06 0L2 10"/>"#
);
lucide!(CIRCLE_DOT, "lb-circle-dot", r#"<circle cx="12" cy="12" r="1"/><circle cx="12" cy="12" r="10"/>"#);
lucide!(
    SETTINGS_2,
    "lb-settings-2",
    r#"<path d="M14 17H5"/><path d="M19 7h-9"/><circle cx="17" cy="17" r="3"/><circle cx="7" cy="7" r="3"/>"#
);
lucide!(X, "lb-x", r#"<path d="M18 6 6 18"/><path d="m6 6 12 12"/>"#);
lucide!(
    TRASH,
    "lb-trash",
    r#"<path d="M10 11v6"/><path d="M14 11v6"/><path d="M19 6v14a2 2 0 0 1-2 2H7a2 2 0 0 1-2-2V6"/><path d="M3 6h18"/><path d="M8 6V4a2 2 0 0 1 2-2h4a2 2 0 0 1 2 2v2"/>"#
);
lucide!(ARROW_UP, "lb-arrow-up", r#"<path d="m5 12 7-7 7 7"/><path d="M12 19V5"/>"#);
lucide!(ARROW_DOWN, "lb-arrow-down", r#"<path d="M12 5v14"/><path d="m19 12-7 7-7-7"/>"#);
lucide!(
    SHIELD_CHECK,
    "lb-shield-check",
    r#"<path d="M20 13c0 5-3.5 7.5-7.66 8.95a1 1 0 0 1-.67-.01C7.5 20.5 4 18 4 13V6a1 1 0 0 1 1-1c2 0 4.5-1.2 6.24-2.72a1.17 1.17 0 0 1 1.52 0C14.51 3.81 17 5 19 5a1 1 0 0 1 1 1z"/><path d="m9 12 2 2 4-4"/>"#
);

lucide!(
    SPARKLES,
    "lb-sparkles",
    r#"<path d="M11.017 2.814a1 1 0 0 1 1.966 0l1.051 5.558a2 2 0 0 0 1.594 1.594l5.558 1.051a1 1 0 0 1 0 1.966l-5.558 1.051a2 2 0 0 0-1.594 1.594l-1.051 5.558a1 1 0 0 1-1.966 0l-1.051-5.558a2 2 0 0 0-1.594-1.594l-5.558-1.051a1 1 0 0 1 0-1.966l5.558-1.051a2 2 0 0 0 1.594-1.594z"/><path d="M20 2v4"/><path d="M22 4h-4"/><circle cx="4" cy="20" r="2"/>"#
);
lucide!(
    MAP_PIN,
    "lb-map-pin",
    r#"<path d="M20 10c0 4.993-5.539 10.193-7.399 11.799a1 1 0 0 1-1.202 0C9.539 20.193 4 14.993 4 10a8 8 0 0 1 16 0"/><circle cx="12" cy="10" r="3"/>"#
);

/// An object face: its outline in a 0 0 100 100 box, and its eyes' middle, spacing and size.
struct Face {
    id: &'static str,
    path: &'static str,
    eyes: (f32, f32, f32, f32),
}

const FACES: &[Face] = &[
    Face {
        id: "circle",
        path: "M50 14A38 38 0 0 1 88 52A38 38 0 0 1 50 90A38 38 0 0 1 12 52A38 38 0 0 1 50 14Z",
        eyes: (50.0, 48.0, 18.0, 1.2),
    },
    Face {
        id: "square",
        path: "M30 16H70A14 14 0 0 1 84 30V70A14 14 0 0 1 70 84H30A14 14 0 0 1 16 70V30A14 14 0 0 1 30 16Z",
        eyes: (50.0, 46.0, 18.0, 1.2),
    },
    Face { id: "triangle", path: "M43 21Q50 10 57 21L87 73Q93 85 79 85H21Q7 85 13 73Z", eyes: (50.0, 62.0, 14.0, 1.0) },
    Face {
        id: "pill",
        path: "M32 28H68A22 22 0 0 1 90 50A22 22 0 0 1 68 72H32A22 22 0 0 1 10 50A22 22 0 0 1 32 28Z",
        eyes: (50.0, 48.0, 18.0, 1.1),
    },
    Face {
        id: "diamond",
        path: "M44 16Q50 10 56 16L84 44Q90 50 84 56L56 84Q50 90 44 84L16 56Q10 50 16 44Z",
        eyes: (50.0, 48.0, 16.0, 1.1),
    },
    Face {
        id: "hexagon",
        path: "M34 16H66Q72 16 75 21L88 45Q91 50 88 55L75 79Q72 84 66 84H34Q28 84 25 79L12 55Q9 50 12 45L25 21Q28 16 34 16Z",
        eyes: (50.0, 48.0, 18.0, 1.15),
    },
    Face {
        id: "heart",
        path: "M50 30C56 18 70 14 80 20C92 28 92 46 82 58L54 85Q50 89 46 85L18 58C8 46 8 28 20 20C30 14 44 18 50 30Z",
        eyes: (50.0, 47.0, 18.0, 1.1),
    },
    Face {
        id: "cloud",
        path: "M30 76C18 76 10 68 10 58C10 48 18 41 27 41C28 29 38 21 50 21C61 21 70 28 72 38C82 38 90 46 90 57C90 68 82 76 71 76Z",
        eyes: (50.0, 54.0, 18.0, 1.1),
    },
    Face {
        id: "leaf",
        path: "M50 8C70 21 84 40 80 58C77 72 65 80 50 84C35 80 23 72 20 58C16 40 30 21 50 8ZM46.5 80H53.5V92H46.5Z",
        eyes: (50.0, 52.0, 16.0, 1.1),
    },
    Face {
        id: "drop",
        path: "M50 10C62 28 80 44 80 62C80 79 67 90 50 90C33 90 20 79 20 62C20 44 38 28 50 10Z",
        eyes: (50.0, 62.0, 16.0, 1.1),
    },
    Face {
        id: "star",
        path: "M47.5 16.4Q50 11 52.5 16.4L62.3 38L85.9 40.7Q91.8 41.4 87.5 45.4L70 61.5L74.7 84.8Q75.9 90.6 70.7 87.7L50 76L29.3 87.7Q24.1 90.6 25.3 84.8L30 61.5L12.5 45.4Q8.2 41.4 14.1 40.7L37.7 38Z",
        eyes: (50.0, 55.0, 12.0, 0.9),
    },
    Face {
        id: "controller",
        path: "M28 22C38 20 44 23 50 23C56 23 62 20 72 22C84 24 90 34 91 48C92 62 91 76 82 80C75 83 69 78 66 72C63 67 58 66 50 66C42 66 37 67 34 72C31 78 25 83 18 80C9 76 8 62 9 48C10 34 16 24 28 22Z",
        eyes: (50.0, 42.0, 16.0, 1.05),
    },
    Face {
        id: "barbell",
        path: "M12 41H12A4 4 0 0 1 16 45V55A4 4 0 0 1 12 59H12A4 4 0 0 1 8 55V45A4 4 0 0 1 12 41ZM18 29H18A4 4 0 0 1 22 33V67A4 4 0 0 1 18 71H18A4 4 0 0 1 14 67V33A4 4 0 0 1 18 29ZM26 17H26A5 5 0 0 1 31 22V78A5 5 0 0 1 26 83H26A5 5 0 0 1 21 78V22A5 5 0 0 1 26 17ZM38 33H62A10 10 0 0 1 72 43V57A10 10 0 0 1 62 67H38A10 10 0 0 1 28 57V43A10 10 0 0 1 38 33ZM74 17H74A5 5 0 0 1 79 22V78A5 5 0 0 1 74 83H74A5 5 0 0 1 69 78V22A5 5 0 0 1 74 17ZM82 29H82A4 4 0 0 1 86 33V67A4 4 0 0 1 82 71H82A4 4 0 0 1 78 67V33A4 4 0 0 1 82 29ZM88 41H88A4 4 0 0 1 92 45V55A4 4 0 0 1 88 59H88A4 4 0 0 1 84 55V45A4 4 0 0 1 88 41Z",
        eyes: (50.0, 50.0, 15.0, 1.05),
    },
    Face {
        id: "mug",
        path: "M22 20H62C67 20 70 23 70 28V72C70 80 64 86 56 86H28C20 86 14 80 14 72V28C14 23 17 20 22 20ZM68 36C80 34 87 42 87 53C87 64 80 72 68 70ZM69 45L69 61C75.5 62 79 58.5 79 53C79 47.5 76 44 69 45Z",
        eyes: (42.0, 49.0, 16.0, 1.15),
    },
    Face {
        id: "lightbulb",
        path: "M36 72V66C36 60 18 55 18 40A32 32 0 0 1 82 40C82 55 64 60 64 66V72ZM36 68H64V77A4 4 0 0 1 60 81H40A4 4 0 0 1 36 77ZM43 78H57V84A4 4 0 0 1 53 88H47A4 4 0 0 1 43 84Z",
        eyes: (50.0, 40.0, 17.0, 1.2),
    },
    Face {
        id: "chat",
        path: "M28 14H72C82 14 90 22 90 32V54C90 64 82 72 72 72H42L25 86C23.5 87.3 21.5 86 22.3 84L27 71.5C17 70 10 63 10 54V32C10 22 18 14 28 14Z",
        eyes: (50.0, 42.0, 18.0, 1.25),
    },
    Face {
        id: "clover",
        path: "M50 18A23 23 0 1 1 82 50A23 23 0 1 1 50 82A23 23 0 1 1 18 50A23 23 0 1 1 50 18Z",
        eyes: (50.0, 50.0, 18.0, 1.15),
    },
    Face {
        id: "cookie",
        path: "M89.5 50C89.5 51.3 89 52.6 88.3 53.8C87.6 54.9 86.3 56 85.3 57C84.3 58 83 58.8 82.1 59.7C81.2 60.6 80.4 61.4 80 62.4C79.6 63.4 79.6 64.5 79.6 65.8C79.6 67.1 79.9 68.6 79.9 70C80 71.4 80.1 73.1 79.7 74.4C79.4 75.7 78.8 77 77.9 77.9C77 78.8 75.7 79.4 74.4 79.7C73.1 80.1 71.4 80 70 79.9C68.6 79.9 67.1 79.6 65.8 79.6C64.5 79.6 63.4 79.6 62.4 80C61.4 80.4 60.6 81.2 59.7 82.1C58.8 83 58 84.3 57 85.3C56 86.3 54.9 87.6 53.8 88.3C52.6 89 51.3 89.5 50 89.5C48.7 89.5 47.4 89 46.2 88.3C45.1 87.6 44 86.3 43 85.3C42 84.3 41.2 83 40.3 82.1C39.4 81.2 38.6 80.4 37.6 80C36.6 79.6 35.5 79.6 34.2 79.6C32.9 79.6 31.4 79.9 30 79.9C28.6 80 26.9 80.1 25.6 79.7C24.3 79.4 23 78.8 22.1 77.9C21.2 77 20.6 75.7 20.3 74.4C19.9 73.1 20 71.4 20.1 70C20.1 68.6 20.4 67.1 20.4 65.8C20.4 64.5 20.4 63.4 20 62.4C19.6 61.4 18.8 60.6 17.9 59.7C17 58.8 15.7 58 14.7 57C13.7 56 12.4 54.9 11.7 53.8C11 52.6 10.5 51.3 10.5 50C10.5 48.7 11 47.4 11.7 46.2C12.4 45.1 13.7 44 14.7 43C15.7 42 17 41.2 17.9 40.3C18.8 39.4 19.6 38.6 20 37.6C20.4 36.6 20.4 35.5 20.4 34.2C20.4 32.9 20.1 31.4 20.1 30C20 28.6 19.9 26.9 20.3 25.6C20.6 24.3 21.2 23 22.1 22.1C23 21.2 24.3 20.6 25.6 20.3C26.9 19.9 28.6 20 30 20.1C31.4 20.1 32.9 20.4 34.2 20.4C35.5 20.4 36.6 20.4 37.6 20C38.6 19.6 39.4 18.8 40.3 17.9C41.2 17 42 15.7 43 14.7C44 13.7 45.1 12.4 46.2 11.7C47.4 11 48.7 10.5 50 10.5C51.3 10.5 52.6 11 53.8 11.7C54.9 12.4 56 13.7 57 14.7C58 15.7 58.8 17 59.7 17.9C60.6 18.8 61.4 19.6 62.4 20C63.4 20.4 64.5 20.4 65.8 20.4C67.1 20.4 68.6 20.1 70 20.1C71.4 20 73.1 19.9 74.4 20.3C75.7 20.6 77 21.2 77.9 22.1C78.8 23 79.4 24.3 79.7 25.6C80.1 26.9 80 28.6 79.9 30C79.9 31.4 79.6 32.9 79.6 34.2C79.6 35.5 79.6 36.6 80 37.6C80.4 38.6 81.2 39.4 82.1 40.3C83 41.2 84.3 42 85.3 43C86.3 44 87.6 45.1 88.3 46.2C89 47.4 89.5 48.7 89.5 50Z",
        eyes: (50.0, 50.0, 18.0, 1.15),
    },
    Face {
        id: "flower",
        path: "M83 50C81.8 51.1 80.4 52.2 79.3 53.1C78.2 54 77.1 54.8 76.3 55.6C75.6 56.4 75 57.1 74.7 58C74.4 58.9 74.5 59.8 74.6 61C74.7 62.1 75.2 63.3 75.5 64.8C75.9 66.2 76.4 67.8 76.7 69.4C77 71 77.2 72.8 77.1 74.4C77 76 76.7 77.7 76.1 79C75.5 80.4 74.6 81.6 73.5 82.4C72.4 83.2 71 83.7 69.5 83.8C68.1 84 66.4 83.8 64.8 83.3C63.3 82.9 61.6 82.1 60.2 81.4C58.7 80.6 57.4 79.6 56.1 78.9C54.9 78.1 53.8 77.3 52.8 76.8C51.8 76.3 50.9 76 50 76C49.1 76 48.2 76.3 47.2 76.8C46.2 77.3 45.1 78.1 43.9 78.9C42.6 79.6 41.3 80.6 39.8 81.4C38.4 82.1 36.7 82.9 35.2 83.3C33.6 83.8 31.9 84 30.5 83.8C29 83.7 27.6 83.2 26.5 82.4C25.4 81.6 24.5 80.4 23.9 79C23.3 77.7 23 76 22.9 74.4C22.8 72.8 23 71 23.3 69.4C23.6 67.8 24.1 66.2 24.5 64.7C24.8 63.3 25.3 62.1 25.4 61C25.5 59.8 25.6 58.9 25.3 58C25 57.1 24.4 56.4 23.7 55.6C22.9 54.8 21.8 54 20.7 53.1C19.6 52.2 18.2 51.1 17 50C15.8 48.9 14.6 47.5 13.7 46.2C12.8 44.8 12.1 43.3 11.8 41.9C11.5 40.5 11.5 38.9 12 37.6C12.4 36.3 13.2 35.1 14.3 34.1C15.4 33.1 16.9 32.3 18.4 31.8C19.9 31.2 21.7 30.9 23.3 30.6C24.9 30.4 26.6 30.4 28.1 30.3C29.5 30.2 30.9 30.2 32 30C33.1 29.8 34 29.5 34.7 29C35.5 28.4 36 27.7 36.5 26.7C37.1 25.7 37.5 24.4 38 23.1C38.5 21.7 39.1 20.1 39.8 18.6C40.5 17.2 41.4 15.5 42.4 14.3C43.4 13.1 44.7 11.9 45.9 11.2C47.2 10.4 48.6 10 50 10C51.4 10 52.8 10.4 54.1 11.2C55.3 11.9 56.6 13.1 57.6 14.3C58.6 15.5 59.5 17.2 60.2 18.6C60.9 20.1 61.5 21.7 62 23.1C62.5 24.4 62.9 25.7 63.5 26.7C64 27.7 64.5 28.4 65.3 29C66 29.5 66.9 29.8 68 30C69.1 30.2 70.5 30.2 71.9 30.3C73.4 30.4 75.1 30.4 76.7 30.6C78.3 30.9 80.1 31.2 81.6 31.8C83.1 32.3 84.6 33.1 85.7 34.1C86.8 35.1 87.6 36.3 88 37.6C88.5 38.9 88.5 40.5 88.2 41.9C87.9 43.3 87.2 44.8 86.3 46.2C85.4 47.5 84.2 48.9 83 50Z",
        eyes: (50.0, 52.0, 16.0, 1.1),
    },
    Face {
        id: "sparkle",
        path: "M89.2 50C89.2 51.1 85.8 52.4 84.5 53.4C83.1 54.4 82.1 55.3 81 56.2C79.9 57 79 57.8 78.1 58.5C77.2 59.3 76.4 59.9 75.6 60.6C74.8 61.3 74.1 61.9 73.4 62.5C72.7 63.1 72 63.7 71.4 64.3C70.7 64.9 70.1 65.4 69.5 66C68.9 66.6 68.3 67.2 67.8 67.8C67.2 68.3 66.6 68.9 66 69.5C65.4 70.1 64.9 70.7 64.3 71.4C63.7 72 63.1 72.7 62.5 73.4C61.9 74.1 61.3 74.8 60.6 75.6C59.9 76.4 59.3 77.2 58.5 78.1C57.8 79 57 79.9 56.2 81C55.3 82.1 54.4 83.1 53.4 84.5C52.4 85.8 51.1 89.2 50 89.2C48.9 89.2 47.6 85.8 46.6 84.5C45.6 83.1 44.7 82.1 43.8 81C43 79.9 42.2 79 41.5 78.1C40.7 77.2 40.1 76.4 39.4 75.6C38.7 74.8 38.1 74.1 37.5 73.4C36.9 72.7 36.3 72 35.7 71.4C35.1 70.7 34.6 70.1 34 69.5C33.4 68.9 32.8 68.3 32.2 67.8C31.7 67.2 31.1 66.6 30.5 66C29.9 65.4 29.3 64.9 28.6 64.3C28 63.7 27.3 63.1 26.6 62.5C25.9 61.9 25.2 61.3 24.4 60.6C23.6 59.9 22.8 59.3 21.9 58.5C21 57.8 20.1 57 19 56.2C17.9 55.3 16.9 54.4 15.5 53.4C14.2 52.4 10.8 51.1 10.8 50C10.8 48.9 14.2 47.6 15.5 46.6C16.9 45.6 17.9 44.7 19 43.8C20.1 43 21 42.2 21.9 41.5C22.8 40.7 23.6 40.1 24.4 39.4C25.2 38.7 25.9 38.1 26.6 37.5C27.3 36.9 28 36.3 28.6 35.7C29.3 35.1 29.9 34.6 30.5 34C31.1 33.4 31.7 32.8 32.2 32.2C32.8 31.7 33.4 31.1 34 30.5C34.6 29.9 35.1 29.3 35.7 28.6C36.3 28 36.9 27.3 37.5 26.6C38.1 25.9 38.7 25.2 39.4 24.4C40.1 23.6 40.7 22.8 41.5 21.9C42.2 21 43 20.1 43.8 19C44.7 17.9 45.6 16.9 46.6 15.5C47.6 14.2 48.9 10.8 50 10.8C51.1 10.8 52.4 14.2 53.4 15.5C54.4 16.9 55.3 17.9 56.2 19C57 20.1 57.8 21 58.5 21.9C59.3 22.8 59.9 23.6 60.6 24.4C61.3 25.2 61.9 25.9 62.5 26.6C63.1 27.3 63.7 28 64.3 28.6C64.9 29.3 65.4 29.9 66 30.5C66.6 31.1 67.2 31.7 67.8 32.2C68.3 32.8 68.9 33.4 69.5 34C70.1 34.6 70.7 35.1 71.4 35.7C72 36.3 72.7 36.9 73.4 37.5C74.1 38.1 74.8 38.7 75.6 39.4C76.4 40.1 77.2 40.7 78.1 41.5C79 42.2 79.9 43 81 43.8C82.1 44.7 83.1 45.6 84.5 46.6C85.8 47.6 89.2 48.9 89.2 50Z",
        eyes: (50.0, 50.0, 14.0, 1.0),
    },
    Face {
        id: "egg",
        path: "M79 54C79.2 55.6 79.3 57.2 79.4 58.8C79.4 60.4 79.3 62 79.2 63.6C79 65.1 78.8 66.7 78.4 68.2C78.1 69.6 77.7 71.1 77.1 72.5C76.6 73.9 76 75.2 75.2 76.5C74.5 77.8 73.7 79 72.8 80.2C71.9 81.3 70.9 82.4 69.9 83.4C68.8 84.3 67.7 85.2 66.5 86C65.3 86.8 64 87.6 62.7 88.2C61.4 88.8 60.1 89.3 58.7 89.7C57.3 90.2 55.8 90.5 54.4 90.7C52.9 90.9 51.5 91 50 91C48.5 91 47.1 90.9 45.6 90.7C44.2 90.5 42.7 90.2 41.3 89.7C39.9 89.3 38.6 88.8 37.3 88.2C36 87.6 34.7 86.8 33.5 86C32.3 85.2 31.2 84.3 30.1 83.4C29.1 82.4 28.1 81.3 27.2 80.2C26.3 79 25.5 77.8 24.8 76.5C24 75.2 23.4 73.9 22.9 72.5C22.3 71.1 21.9 69.6 21.6 68.2C21.2 66.7 21 65.1 20.8 63.6C20.7 62 20.6 60.4 20.6 58.8C20.7 57.2 20.8 55.6 21 54C21.2 52.4 21.5 50.8 21.8 49.2C22.2 47.6 22.6 46 23.1 44.4C23.6 42.9 24.2 41.3 24.8 39.8C25.5 38.4 26.2 36.9 26.9 35.5C27.6 34.1 28.4 32.8 29.2 31.5C30.1 30.2 30.9 29 31.8 27.8C32.7 26.7 33.6 25.6 34.6 24.6C35.5 23.7 36.5 22.8 37.5 22C38.5 21.2 39.5 20.4 40.5 19.8C41.6 19.2 42.6 18.7 43.7 18.3C44.7 17.8 45.8 17.5 46.8 17.3C47.9 17.1 48.9 17 50 17C51.1 17 52.1 17.1 53.2 17.3C54.2 17.5 55.3 17.8 56.3 18.3C57.4 18.7 58.4 19.2 59.5 19.8C60.5 20.4 61.5 21.2 62.5 22C63.5 22.8 64.5 23.7 65.4 24.6C66.4 25.6 67.3 26.7 68.2 27.8C69.1 29 69.9 30.2 70.8 31.5C71.6 32.8 72.4 34.1 73.1 35.5C73.8 36.9 74.5 38.4 75.2 39.8C75.8 41.3 76.4 42.9 76.9 44.4C77.4 46 77.8 47.6 78.2 49.2C78.5 50.8 78.8 52.4 79 54Z",
        eyes: (50.0, 58.0, 17.0, 1.15),
    },
    Face {
        id: "pentagon",
        path: "M41.2 18.4Q50 12 58.8 18.4L81.2 34.6Q89.9 41 86.6 51.4L78 77.6Q74.7 88 63.8 88L36.2 88Q25.3 88 22 77.6L13.4 51.4Q10.1 41 18.8 34.6Z",
        eyes: (50.0, 58.0, 18.0, 1.15),
    },
    Face {
        id: "pebble",
        path: "M89.4 50C89.7 51.7 89.8 53.5 89.6 55.2C89.5 56.9 89.1 58.7 88.6 60.3C88 62 87.2 63.6 86.3 65C85.4 66.5 84.2 67.8 83 69C81.7 70.2 80.3 71.3 78.9 72.2C77.4 73 75.9 73.8 74.4 74.4C72.8 75 71.3 75.4 69.8 75.7C68.2 76.1 66.7 76.3 65.3 76.5C63.9 76.7 62.5 76.8 61.1 76.9C59.8 77 58.5 77 57.3 77.1C56 77.2 54.8 77.3 53.6 77.5C52.4 77.6 51.2 77.8 50 77.9C48.8 78.1 47.5 78.3 46.2 78.5C44.9 78.7 43.6 78.9 42.2 79.1C40.8 79.2 39.4 79.3 37.9 79.3C36.4 79.3 34.8 79.2 33.3 78.9C31.8 78.7 30.2 78.3 28.7 77.8C27.1 77.3 25.6 76.6 24.2 75.8C22.8 74.9 21.5 73.9 20.3 72.8C19.1 71.7 18 70.4 17 69C16.1 67.7 15.3 66.2 14.7 64.6C14.1 63.1 13.7 61.4 13.4 59.8C13.1 58.2 13 56.5 13 54.9C13 53.2 13.2 51.6 13.4 50C13.7 48.4 14.1 46.8 14.5 45.3C15 43.8 15.6 42.4 16.2 40.9C16.8 39.5 17.5 38.2 18.2 36.8C19 35.5 19.8 34.3 20.6 33C21.5 31.8 22.3 30.6 23.3 29.5C24.2 28.4 25.2 27.3 26.3 26.3C27.3 25.3 28.5 24.3 29.6 23.4C30.8 22.6 32 21.8 33.3 21.1C34.6 20.4 35.9 19.8 37.3 19.3C38.6 18.8 40 18.4 41.5 18.1C42.9 17.9 44.3 17.7 45.7 17.7C47.2 17.7 48.6 17.8 50 17.9C51.4 18.1 52.8 18.4 54.1 18.8C55.4 19.1 56.8 19.6 58 20.1C59.3 20.5 60.5 21.1 61.7 21.7C62.9 22.3 64.1 22.9 65.3 23.5C66.5 24.1 67.6 24.8 68.8 25.5C70 26.2 71.1 26.9 72.3 27.7C73.5 28.5 74.7 29.3 75.9 30.2C77 31.1 78.2 32 79.4 33C80.5 34.1 81.7 35.2 82.8 36.4C83.8 37.7 84.9 39 85.7 40.4C86.6 41.8 87.4 43.4 88 45C88.7 46.6 89.2 48.3 89.4 50Z",
        eyes: (50.0, 50.0, 18.0, 1.15),
    },
    // controller, barbell, mug, lightbulb, sprout and watering-can are from open-bot-avatar's examples. Copyright (c) 2026 Dominik Scholz, MIT License:
    // permission is granted, free of charge, to deal in the Software without restriction, provided this notice
    // is kept; the Software is provided "as is", without warranty of any kind.
    Face {
        id: "sprout",
        path: "M49.5 19H50.5A3 3 0 0 1 53.5 22V46H46.5V22A3 3 0 0 1 49.5 19ZM49 38C36 41 22.5 36 17.6 23.4A1.4 1.4 0 0 1 18.4 21.6C29 17.5 41.5 21.5 49 34ZM51 30C57 14.5 72 8.5 82.6 11.8A1.4 1.4 0 0 1 83.5 13.4C80.5 27.5 66 35.5 51 34ZM24 44H76A4 4 0 0 1 80 48V54A4 4 0 0 1 76 58H24A4 4 0 0 1 20 54V48A4 4 0 0 1 24 44ZM24 56H76L71 84C70.4 87.5 68 90 64.5 90H35.5C32 90 29.6 87.5 29 84Z",
        eyes: (50.0, 71.0, 16.0, 1.05),
    },
    Face {
        id: "watering-can",
        path: "M32 38H62C68 38 71 41 72 47L74 76C74.5 82 70 86 64 86H30C24 86 19.5 82 20 76L22 47C23 41 26 38 32 38ZM23 63C14 63 8.5 57 8.5 48C8.5 37 13 30.5 19 30.5C25 30.5 28.5 34 30 39.5L26 52ZM23.5 42C22 38 20 36 17.5 36C15 36 14 41 14 48C14 54 16 57.5 22 58L23.5 47ZM69 66C75 61 78 55 80 46.5L88 49.5C85 62 80 73 72 81ZM78.7 43A7 4.5 25 0 1 91.3 49A7 4.5 25 0 1 78.7 43Z",
        eyes: (47.0, 61.0, 16.0, 1.15),
    },
];

/// Whether one of the bot's chats has a turn running.
fn bot_working(s: &Host, bot: &str) -> bool {
    s.chats_of(bot).iter().any(|c| s.store.live(&c.id).is_some() || c.running_turn.is_some())
}

/// A bot's face where it stands for the bot itself: it moves while the window is in front.
fn moving_face(s: &Host, bot: &Bot, size: f32, doing: Doing, place: &str) -> El {
    lively(bot, size, s.window_focused.then_some(doing), place)
}

/// How a bot's face moves: at work while a turn of it runs, glad for a moment once it has answered, else at rest.
fn doing(s: &Host, bot: &str, working: bool) -> Doing {
    if working {
        Doing::Working
    } else if s.doings.glad(bot) {
        Doing::Done
    } else {
        Doing::Idle
    }
}

/// The face leading the line under a turn: small, at work while it runs, glad for a moment once it has answered.
pub(crate) fn working_face(s: &Host, bot: &Bot, working: bool) -> El {
    moving_face(s, bot, 20.0, doing(s, &bot.id, working), "status")
}

/// The drawn faces a bot can take, in the order the picker shows them.
pub(crate) fn face_ids() -> impl Iterator<Item = &'static str> {
    FACES.iter().map(|f| f.id)
}

/// The colour of a face's eyes: white, so they stand out on every colour a face can take.
pub(crate) const EYES: &str = "#ffffff";

/// A face's eyes in its 100 by 100 box: the middle between them, the gap between their centres, and each pill's
/// width and height.
#[derive(Clone, Copy)]
pub(crate) struct Eyes {
    pub x: f32,
    pub y: f32,
    pub spacing: f32,
    pub w: f32,
    pub h: f32,
}

fn eyes_of(face: &Face) -> Eyes {
    let (x, y, spacing, scale) = face.eyes;
    Eyes { x, y, spacing, w: 4.0 * scale, h: 11.0 * scale }
}

/// A drawing made once and kept for the run of the app.
fn made_icon(name: String, body: String) -> &'static Icon {
    static MADE: OnceLock<Mutex<HashMap<String, &'static Icon>>> = OnceLock::new();
    let mut made = MADE.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner());
    made.entry(name.clone()).or_insert_with(|| {
        let name: &'static str = Box::leak(name.into_boxed_str());
        Box::leak(Box::new(Icon { name, view: 100.0, body: Box::leak(body.into_boxed_str()) }))
    })
}

/// The face by its id; one that is not known gets the first.
#[expect(clippy::indexing_slicing, reason = "FACES is a constant list that is not empty")]
fn face_of(id: &str) -> &'static Face {
    FACES.iter().find(|f| f.id == id).unwrap_or(&FACES[0])
}

/// A face's drawing, eyes and all.
pub(crate) fn face_icon(id: &str) -> &'static Icon {
    let face = face_of(id);
    let Eyes { x, y, spacing, w, h } = eyes_of(face);
    let eye = |cx: f32| {
        format!(
            r##"<rect x="{}" y="{}" width="{w}" height="{h}" rx="{}" fill="{EYES}"/>"##,
            cx - w / 2.0,
            y - h / 2.0,
            w / 2.0
        )
    };
    let body =
        format!(r#"<path d="{}" fill="currentColor"/>{}{}"#, face.path, eye(x - spacing / 2.0), eye(x + spacing / 2.0));
    made_icon(format!("lb-face-{}", face.id), body)
}

/// A face's eyes smiling, each an arc bowed upward over where the open eye stands, for a bot that has just finished
/// its work. Drawn over the outline in the face's own box.
pub(crate) fn happy_eyes(id: &str) -> &'static Icon {
    let face = face_of(id);
    let Eyes { x, y, spacing, w, h } = eyes_of(face);
    // As wide as the open eye and a half, its ends a little below the eye's middle, bowed up to near its top.
    let (half, base, peak, stroke) = (w * 0.72, y + h * 0.1, y - h * 0.42, w * 0.6);
    let arc = |cx: f32| {
        format!(
            r#"<path d="M{} {base}Q{cx} {peak} {} {base}" fill="none" stroke="currentColor" stroke-width="{stroke}" stroke-linecap="round"/>"#,
            cx - half,
            cx + half
        )
    };
    made_icon(format!("lb-happy-{}", face.id), format!("{}{}", arc(x - spacing / 2.0), arc(x + spacing / 2.0)))
}

/// A face's outline without its eyes, and where the eyes go: for a face whose eyes move on their own.
pub(crate) fn face_body(id: &str) -> (&'static Icon, Eyes) {
    let face = face_of(id);
    let body = format!(r#"<path d="{}" fill="currentColor"/>"#, face.path);
    (made_icon(format!("lb-body-{}", face.id), body), eyes_of(face))
}

/// Colours for a bot that has none of its own, picked by its id so it keeps the same one everywhere.
/// The first is the app's own green, the colour a new bot starts with.
pub(crate) const COLORS: [&str; 11] = [
    "#2b8152", "#4f6bed", "#7c5cff", "#c026d3", "#e11d74", "#e5484d", "#f97316", "#d4a017", "#0d9488", "#0891b2",
    "#64748b",
];

pub fn bot_color(bot: &Bot) -> Color {
    // A figure brings its colour, whatever the bot was given before it had one.
    let figure = bot.avatar.as_deref().and_then(|a| a.trim().strip_prefix("object:")).and_then(crate::mascots::color);
    if let Some(own) = figure.and_then(rune::color::hex) {
        return own;
    }
    if let Some(own) = bot.color.as_deref().and_then(rune::color::hex) {
        return own;
    }
    let sum = bot.id.bytes().fold(0u32, |h, b| h.wrapping_mul(31).wrapping_add(b as u32));
    // The index is within the list; the fallback is the first colour, the app's own green.
    hex(COLORS.get(sum as usize % COLORS.len()).copied().unwrap_or("#2b8152"))
}

/// A bot's face: an object of its own (`object:<id>`), drawn or pictured, else a short emoji on its colour, else a circle. A still
/// picture; [`lively`] draws one that moves.
pub fn avatar(bot: &Bot, size: f32) -> El {
    let color = bot_color(bot);
    match bot.avatar.as_deref().map(str::trim).filter(|a| !a.is_empty()) {
        Some(a) if a.starts_with("object:") => match crate::mascots::picture(&a["object:".len()..]) {
            Some(px) => el().w(size).h(size).pixels(&px),
            None => icon(face_icon(&a["object:".len()..]), size).color(color),
        },
        Some(a) if a.chars().count() <= 4 => el()
            .w(size)
            .h(size)
            .radius(size / 2.0)
            .fill(color.alpha(0.22))
            .center()
            .child(text(a.to_owned()).font(style(size * 0.5, 400.0))),
        _ => icon(face_icon("circle"), size).color(color),
    }
}

fn icon_button(p: &Pal, key: &str, what: &'static Icon, label: &str, on: bool) -> El {
    el().key(key.to_owned())
        .role("button")
        .label(label.to_owned())
        .w(40.0)
        .h(40.0)
        .radius(20.0)
        .center()
        .fill(if on { soft(p) } else { Color::TRANSPARENT })
        .hover(soft(p))
        .child(icon(what, 20.0).color(p.text))
}

// ---------------------------------------------------------------------------------------------------------------
// Words

/// `13:01` today, the weekday this week, else the day and month: short enough for the end of a list row.
pub fn short_time(ms: i64, now: i64) -> String {
    let (t, n) = (rune::LocalTime::at(ms), rune::LocalTime::at(now));
    if (t.year, t.month, t.day) == (n.year, n.month, n.day) {
        return format!("{:02}:{:02}", t.hour, t.minute);
    }
    if now - ms < 6 * 86_400_000 && now >= ms {
        let days = (ms / 1000 + t.offset as i64).div_euclid(86_400);
        return [t!("shell_weekday_short_0"), t!("shell_weekday_short_1"), t!("shell_weekday_short_2"), t!("shell_weekday_short_3"), t!("shell_weekday_short_4"), t!("shell_weekday_short_5"), t!("shell_weekday_short_6")].get(days.rem_euclid(7) as usize).copied().unwrap_or_default().to_owned();
    }
    format!("{:02}.{:02}", t.day, t.month)
}

/// When a message was written, over it in the chat: `Bugün 22:04`, `Dün 09:10`, the weekday within the week, else
/// the date, with the year when it is not this one.
pub fn day_label(ms: i64, now: i64) -> String {
    let (t, n) = (rune::LocalTime::at(ms), rune::LocalTime::at(now));
    let clock = format!("{:02}:{:02}", t.hour, t.minute);
    let day = |at: i64, offset: i32| (at / 1000 + offset as i64).div_euclid(86_400);
    let (when, today) = (day(ms, t.offset), day(now, n.offset));
    let weekdays: [&str; 7] = [t!("shell_weekday_0"), t!("shell_weekday_1"), t!("shell_weekday_2"), t!("shell_weekday_3"), t!("shell_weekday_4"), t!("shell_weekday_5"), t!("shell_weekday_6")];
    let months: [&str; 12] =
        [t!("shell_month_0"), t!("shell_month_1"), t!("shell_month_2"), t!("shell_month_3"), t!("shell_month_4"), t!("shell_month_5"), t!("shell_month_6"), t!("shell_month_7"), t!("shell_month_8"), t!("shell_month_9"), t!("shell_month_10"), t!("shell_month_11")];
    let month = months.get((t.month as usize).clamp(1, 12) - 1).copied().unwrap_or_default();
    match today - when {
        0 => t!("shell_day_today", clock = clock),
        1 => t!("shell_day_yesterday", clock = clock),
        2..=6 => t!("shell_day_weekday", day = weekdays.get(when.rem_euclid(7) as usize).copied().unwrap_or_default(), clock = clock),
        _ if t.year == n.year => t!("shell_day_date", day = t.day, month = month, clock = clock),
        _ => t!("shell_day_date_year", day = t.day, month = month, year = t.year, clock = clock),
    }
}

/// When something comes next: `bugün 21:00`, `yarın 09:00`, the weekday within the week, else the date.
pub fn next_when(ms: i64, now: i64) -> String {
    let (t, n) = (rune::LocalTime::at(ms), rune::LocalTime::at(now));
    let clock = format!("{:02}:{:02}", t.hour, t.minute);
    let day = |at: i64, offset: i32| (at / 1000 + offset as i64).div_euclid(86_400);
    let (when, today) = (day(ms, t.offset), day(now, n.offset));
    let weekdays: [&str; 7] = [t!("shell_weekday_0"), t!("shell_weekday_1"), t!("shell_weekday_2"), t!("shell_weekday_3"), t!("shell_weekday_4"), t!("shell_weekday_5"), t!("shell_weekday_6")];
    let months: [&str; 12] =
        [t!("shell_month_0"), t!("shell_month_1"), t!("shell_month_2"), t!("shell_month_3"), t!("shell_month_4"), t!("shell_month_5"), t!("shell_month_6"), t!("shell_month_7"), t!("shell_month_8"), t!("shell_month_9"), t!("shell_month_10"), t!("shell_month_11")];
    match when - today {
        0 => t!("shell_next_today", clock = clock),
        1 => t!("shell_next_tomorrow", clock = clock),
        2..=6 => t!("shell_next_weekday", day = weekdays.get(when.rem_euclid(7) as usize).copied().unwrap_or_default(), clock = clock),
        _ => t!("shell_next_date", day = t.day, month = months.get((t.month as usize).clamp(1, 12) - 1).copied().unwrap_or_default(), clock = clock),
    }
}

/// A routine's line under its name: paused, or how often and when it runs next.
fn routine_line(r: &protocol::Routine, now: i64) -> String {
    let words = panels::schedule_words(&r.schedule);
    let mut chars = words.chars();
    let words = chars.next().map(|c| c.to_uppercase().chain(chars).collect()).unwrap_or(words);
    match (r.enabled, r.next_run_at) {
        (false, _) => t!("shell_routine_paused", words = words),
        (true, Some(at)) => t!("shell_routine_next", words = words, when = next_when(at, now)),
        (true, None) => words,
    }
}

/// A message's words on one line.
fn one_line(m: &ChatMessage) -> String {
    let words = crate::plain(&m.parts);
    let words = if !words.trim().is_empty() {
        words
    } else if m.parts.iter().any(|p| matches!(p, protocol::Part::Card { .. })) {
        t!("shell_asked_question").to_owned()
    } else if let Some(why) = m.error.as_deref().filter(|e| !e.trim().is_empty()) {
        // A turn that failed before it wrote anything still tells the person why.
        t!("shell_error_line", why = why)
    } else {
        words
    };
    words.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// What a bot row says under its name: its newest message that has words, newest first.
fn preview<'a>(messages: impl IntoIterator<Item = &'a ChatMessage>) -> Option<String> {
    let mut messages: Vec<&ChatMessage> = messages.into_iter().collect();
    messages.sort_by_key(|m| std::cmp::Reverse(m.created_at));
    // A line of what happened (a run starting, a message between bots) is not what was last said.
    messages.into_iter().filter(|m| m.event.is_none()).map(one_line).find(|w| !w.is_empty())
}

impl Host {
    /// The bot's chats, the one with the latest word first.
    pub(crate) fn chats_of(&self, bot: &str) -> Vec<&Chat> {
        // A meeting's chat is where the bot wrote its minutes; it lives on the meetings page, not in the bot's row. A
        // thread's chat is shown as a line in the chat it came from.
        let mut chats: Vec<&Chat> = self.store.chats().iter().filter(|c| c.bot == bot && c.meeting.is_none() && c.thread_of.is_none() && c.group.is_none()).collect();
        let at = |c: &Chat| self.store.messages(&c.id).last().map_or(0, |m| m.created_at);
        chats.sort_by_key(|c| std::cmp::Reverse(at(c)));
        chats
    }

    /// The bot's latest message in any of its chats.
    fn bot_last(&self, bot: &str) -> Option<&ChatMessage> {
        // What other bots write to it, and its answers to them, are theirs to read: lines in the chats say they came.
        self.store
            .chats()
            .iter()
            .filter(|c| c.bot == bot && c.meeting.is_none() && c.thread_of.is_none() && c.group.is_none() && c.from_bot.is_none())
            // A routine's runs are read on the routine's page; the bot's row shows what was said with the person.
            .filter(|c| c.routine.is_none())
            .filter_map(|c| self.store.messages(&c.id).last())
            .max_by_key(|m| m.created_at)
    }

    /// Whether the bot has words the person has not read. An exchange with another bot leaves no dot: the person
    /// reads it from the line in the chat that sent it.
    pub(crate) fn bot_unread(&self, bot: &str) -> bool {
        self.chats_of(bot).iter().any(|c| c.from_bot.is_none() && self.unread(&c.id))
    }

    /// Whether a bot wrote in `chat` after it was last looked at (or after the app started).
    pub(crate) fn unread(&self, chat: &str) -> bool {
        let shown = self.chat.as_deref() == Some(chat) && self.screen == panels::Screen::Chat;
        if shown || crate::side_chat::shown(self).is_some_and(|x| x.chat == chat) {
            return false;
        }
        if self.marked_unread.contains(chat) {
            return true;
        }
        let since = self.seen.get(chat).copied().unwrap_or(self.started_ms).max(self.started_ms);
        // A line of what happened after a bot's reply (a message between bots) leaves the reply unread.
        self.store.messages(chat).iter().rev().find(|m| m.event.is_none()).is_some_and(|m| matches!(m.author, Author::Bot { .. }) && m.created_at > since)
    }

    /// A question or form one of the bot's chats waits on.
    pub(crate) fn waiting(&self, bot: &str) -> Option<&protocol::Card> {
        self.chats_of(bot)
            .into_iter()
            .filter_map(|c| self.store.waiting_card(&c.id))
            .find(|c| matches!(c.spec, protocol::CardSpec::Question { .. } | protocol::CardSpec::Form { .. }))
    }

    /// The bot whose chat is open.
    pub(crate) fn open_bot_id(&self) -> Option<&str> {
        let chat = self.chat.as_deref()?;
        // A group chat is with no one bot; the bot on its row only keeps the row valid.
        self.store.chats().iter().find(|c| c.id == chat && c.group.is_none()).map(|c| c.bot.as_str())
    }

    /// Opens the bot's chat with words the person has not read, else its latest chat that is not a routine's (its main
    /// one), or any it has, or a new one.
    /// Opens a bot's chat after the one open was deleted. With none of the person's own left, the server is making a
    /// fresh one: it opens when it comes, rather than a chat of a routine or of another bot in the meantime.
    pub(crate) fn open_after_delete(&mut self, bot: &str) {
        if self.chats_of(bot).iter().any(|c| own_chat(c)) {
            self.open_bot_chat(bot);
        } else {
            self.main_coming = Some(bot.to_owned());
        }
    }

    pub(crate) fn open_bot_chat(&mut self, bot: &str) {
        let pick = chat_to_open(&self.chats_of(bot), |c| self.unread(c), self.now_ms);
        self.chats_menu = false;
        self.model_menu = None;
        match pick {
            Some(id) => self.select(&id),
            None => self.open_chat(bot.to_owned()),
        }
    }

    /// The chat a question waits in, rather than the bot's main chat.
    pub(crate) fn open_waiting(&mut self, chat: &str) {
        self.chats_menu = false;
        self.model_menu = None;
        self.select(chat);
    }
}

/// A chat the person writes in with the bot: not a routine's, a task's or one another bot writes in.
pub(crate) fn own_chat(c: &Chat) -> bool {
    c.routine.is_none() && c.task.is_none() && c.from_bot.is_none() && c.meeting.is_none() && c.thread_of.is_none() && c.group.is_none()
}

/// Which of a bot's chats (latest first) opening the bot shows. A chat with unread words comes first: the bot's dot
/// says it has some, and a routine's run writes only in its own chat, so opening the main one would leave the dot on
/// with no way to its words. Then the person's own latest chat that is not put away; with none of their own, none,
/// and a new one is made.
fn chat_to_open(chats: &[&Chat], unread: impl Fn(&str) -> bool, now: i64) -> Option<String> {
    let own = |c: &&&Chat| own_chat(c);
    chats
        .iter()
        .find(|c| c.from_bot.is_none() && unread(&c.id))
        .or_else(|| chats.iter().filter(own).find(|c| !crate::chat_menu::away(c, now)))
        .or_else(|| chats.iter().find(own))
        .map(|c| c.id.clone())
}

// ---------------------------------------------------------------------------------------------------------------
// The left column

/// The list's sections as shown, in order: waiting bots first, then the team spaces, the folders, the person's own and
/// those shared with them, each narrowed by the search and the unread switch. With the list on one side ("Ben" or
/// "Takım"), the other side's sections and bots are left out.
pub(crate) fn sections(s: &Host) -> Vec<(String, String, Vec<&Bot>)> {
    let wanted = s.bot_search.as_ref().map(|e| e.text.trim().to_lowercase()).filter(|q| !q.is_empty());
    let side = s.shown_side();
    let live = |b: &&Bot| {
        b.archived != Some(true)
            && wanted.as_ref().is_none_or(|q| b.name.to_lowercase().contains(q.as_str()))
            && (!s.only_unread || s.bot_unread(&b.id))
            && side.is_none_or(|x| s.side_of(b) == x)
    };
    let on = |x: Side| side.is_none_or(|y| y == x);
    let groups = s.store.groups();
    let mut sections: Vec<(String, String, Vec<&Bot>)> = Vec::new();
    // A bot that waits for an answer leaves its place for the top of the list.
    let waits = |b: &Bot| s.waiting(&b.id).is_some();
    // So does a pinned bot, for the faces above the sections.
    let placed = |b: &&Bot| live(b) && !waits(b) && !s.is_pinned(&b.id);
    let in_section = |key: &str| s.in_order(s.store.bots().iter().filter(placed).filter(|b| s.section_of(b) == key).collect());
    sections.push((
        "waiting".into(),
        t!("shell_section_waiting").into(),
        s.store.bots().iter().filter(live).filter(|b| waits(b)).collect(),
    ));
    let spaces = groups.iter().filter(|g| g.kind.is_some() && on(Side::Team) && s.lists_space(g));
    let folders = groups.iter().filter(|g| g.kind.is_none() && on(Side::Me));
    for g in spaces.chain(folders) {
        sections.push((g.id.clone(), g.name.clone(), in_section(&g.id)));
    }
    let loose = if on(Side::Me) { in_section(PRIVATE) } else { Vec::new() };
    let shared = if on(Side::Team) { in_section("shared") } else { Vec::new() };
    let alone = sections.iter().all(|(_, _, b)| b.is_empty()) && shared.is_empty();
    if on(Side::Me) {
        sections.push((PRIVATE.into(), if alone { String::new() } else { t!("shell_section_private").into() }, loose));
    }
    sections.push(("shared".into(), t!("shell_section_shared").into(), shared));
    sections
}

/// The pinned bots as the faces at the top show them: those the list's search and unread switch leave, in the
/// person's order, without those waiting for an answer, which head the list instead.
pub(crate) fn pinned_bots(s: &Host) -> Vec<&Bot> {
    let side = s.shown_side();
    let wanted = s.bot_search.as_ref().map(|e| e.text.trim().to_lowercase()).filter(|q| !q.is_empty());
    let shown = s.store.bots().iter().filter(|b| {
        b.archived != Some(true)
            && s.is_pinned(&b.id)
            && s.waiting(&b.id).is_none()
            && wanted.as_ref().is_none_or(|q| b.name.to_lowercase().contains(q.as_str()))
            && (!s.only_unread || s.bot_unread(&b.id))
            && side.is_none_or(|x| s.side_of(b) == x)
    });
    s.in_order(shown.collect())
}

/// The bots in the list's order, for ⌘1–9 and ⌘⇧[ ]: those waiting, the pinned ones, then the sections.
pub(crate) fn bot_order(s: &Host) -> Vec<String> {
    let mut sections = sections(s).into_iter();
    let waiting = sections.next().into_iter().flat_map(|(_, _, bots)| bots);
    let rest = sections.flat_map(|(_, _, bots)| bots);
    waiting.chain(pinned_bots(s)).chain(rest).map(|b| b.id.clone()).collect()
}

pub fn sidebar(s: &Host, p: &Pal, leading: f32) -> El {
    let top = strip(s, p, leading);
    let wanted = s.bot_search.as_ref().map(|e| e.text.trim().to_lowercase()).filter(|q| !q.is_empty());
    let live = |b: &&Bot| {
        b.archived != Some(true)
            && wanted.as_ref().is_none_or(|q| b.name.to_lowercase().contains(q.as_str()))
            && (!s.only_unread || s.bot_unread(&b.id))
    };
    let groups = s.store.groups();
    let mut list = col().key("sidebar-list").w_full().px(8.0).pb(12.0).children(crate::spaces::switch(s, p));
    let sections = sections(s);
    let dragging = s.dragging.is_some();
    let narrowed = !s.drag_on();
    for (key, name, bots) in sections {
        let folder = groups.iter().any(|g| g.id == key);
        // A space takes bots from the other side of the list, which a drag cannot reach, so it offers to add them.
        let adds = groups.iter().any(|g| g.id == key && g.kind.is_some()) && !s.space_candidates(&key).is_empty();
        // A section a bot can be dropped in; the waiting and shared ones are not the person's to arrange.
        let spot = (folder || key == PRIVATE).then(|| Spot::Section(key.clone()));
        // An empty folder stays, to drop bots in; "Özel" shows empty only while a bot is dragged or beside folders.
        let keep = !narrowed && (folder || (key == PRIVATE && (dragging || groups.iter().any(|g| g.kind.is_none()))));
        if bots.is_empty() && !keep {
            if key == "waiting" {
                list = list.child(pinned_area(s, p));
            }
            continue;
        }
        if !name.is_empty() {
            let mut heading = row()
                .key(format!("section-{key}"))
                .px(16.0)
                .pt(12.0)
                .pb(4.0)
                .gap(6.0)
                .center_y()
                .child(text(name).font(style(13.0, 600.0)).color(p.muted).truncate())
                .children(adds.then(spacer))
                .children(adds.then(|| crate::space_pick::add_button(p, &key)))
                .children((key == "waiting").then(|| {
                    el().key("waiting-count")
                        .px(6.0)
                        .h(16.0)
                        .radius(8.0)
                        .fill(hex("#f59e0b"))
                        .center()
                        .child(text(bots.len().to_string()).font(style(10.0, 700.0)).color(hex("#000000")))
                }));
            if folder {
                let group = key.clone();
                heading = heading.on_secondary_press(move |s: &mut Host, at: rune::PointerPress, _: &mut Tx| {
                    s.menu = Some(ui::OpenMenu::at(ui::MenuFor::Group(group.clone()), at));
                });
            }
            list = list.child(heading);
        }
        let ids: Vec<String> = bots.iter().map(|b| b.id.clone()).collect();
        let mut rows = col().key(format!("rows-{key}")).w_full();
        for (i, bot) in bots.into_iter().enumerate() {
            rows = rows.child(bot_row(s, p, bot, spot.clone(), ids.get(i + 1).cloned()));
        }
        if let Some(spot) = &spot {
            if ids.is_empty() {
                if adds && !dragging {
                    rows = rows.child(crate::space_pick::add_hint(p, &key));
                } else {
                    let words = if dragging { t!("shell_drop_here") } else { t!("shell_drag_here") };
                    rows = rows.child(drop_hint(p, &key, words));
                }
            }
            let whole = s.drop_at.as_ref() == Some(&DropAt { spot: spot.clone(), before: None, whole: true });
            let boxed = col()
                .key(format!("section-box-{key}"))
                .w_full()
                .radius(16.0)
                .fill(if whole { p.layer2 } else { Color::TRANSPARENT })
                .child(rows);
            list = list.child(drop_on_section(boxed, spot.clone()));
        } else {
            list = list.child(rows);
        }
        if key == "waiting" {
            list = list.child(pinned_area(s, p));
        }
    }
    // The group chats come under the bots, each on its side.
    list = list.children(group::section(s, p));
    let any = s.store.bots().iter().any(|b| b.archived != Some(true));
    if !any {
        list = list.child(
            col()
                .key("no-bots")
                .mx(4.0)
                .mt(24.0)
                .padding(24.0)
                .gap(12.0)
                .radius(16.0)
                .border(1.0, p.border)
                .center()
                .child(text(t!("shell_no_bots")).color(p.muted))
                .child(button(p, "first-bot", t!("shell_first_bot"), Variant::Neutral, None, true).on_press_tx(
                    |s: &mut Host, tx: &mut Tx| s.open_new_bot_box(tx),
                )),
        );
    } else if s.only_unread && !s.store.bots().iter().filter(live).any(|_| true) {
        list = list.child(empty_line(p, t!("shell_no_unread")));
    } else if wanted.is_some() && !s.store.bots().iter().filter(live).any(|_| true) {
        list = list.child(empty_line(p, t!("shell_no_bot_named")));
    }
    crate::wallpaper::pane(s, col().key("sidebar").w(s.prefs.sidebar).h_full(), p.bg_deep)
        .border_sides([0.0, 1.0, 0.0, 0.0], p.border_muted)
        .child(top)
        .child(
            col().key("sidebar-scroll")
                .w_full()
                .grow(1.0)
                .scroll(ScrollSpec { stick_bottom: false })
                .child(list)
                .on_secondary_press(|s: &mut Host, at: rune::PointerPress, _: &mut Tx| {
                    s.menu = Some(ui::OpenMenu::at(ui::MenuFor::List, at));
                })
                // Over no row and no section a drop does nothing, and no line shows where it would land.
                .accepts_payload(|_: &Host, d: &DragPayload| d.is::<Dragged>())
                .on_payload_hover(|s: &mut Host, _: &rune::PayloadHover, _: &mut Tx| s.drop_at = None)
                .on_payload_drop(|s: &mut Host, _: &DragPayload, _: PointerEvent, _: &mut Tx| s.drop_at = None),
        )
        .child(toolbar(s, p))
        .child(person(s, p))
        .child(sidebar_edge())
}

/// The bar under the list: the day, tasks, meetings, apps and discovery, each a page of the main area. A tile shows
/// only its icon; its name is in the tooltip and read out.
fn toolbar(s: &Host, p: &Pal) -> El {
    use crate::today::Tool;
    let mut bar = row().key("toolbar").w_full().px(8.0).pt(6.0).pb(4.0).gap(2.0).border_sides([1.0, 0.0, 0.0, 0.0], p.border_muted);
    for tool in Tool::ALL {
        let what = tool.icon();
        let on = s.screen == panels::Screen::Tool(tool);
        bar = bar.child(
            el().key(format!("tool-{}", tool.key()))
                .role("button")
                .label(tool.name())
                .help(tool.name())
                .grow(1.0)
                .min_w(0.0)
                .h(40.0)
                .radius(12.0)
                .center()
                .fill(if on { soft(p) } else { Color::TRANSPARENT })
                .hover(soft(p))
                .child(icon(what, 20.0).color(if on { p.text } else { p.muted }))
                .on_press(move |s: &mut Host| s.open_tool(tool)),
        );
    }
    bar
}

/// The height of the top rows (the list's, the chat's, a page's), and of the window's titlebar band the traffic
/// lights are centred in, so they line up with the rows' buttons.
pub const TOP_ROW: f32 = 56.0;

/// The list's right edge, dragged to widen or narrow the list; a double click gives it its first width back.
fn sidebar_edge() -> El {
    use crate::prefs::{SIDEBAR, SIDEBAR_MAX, SIDEBAR_MIN};
    el().key("sidebar-edge")
        .pin(None, Some(0.0), Some(0.0), Some(0.0))
        .w(6.0)
        .cursor(rune::Cursor::ResizeColumn)
        .help(t!("shell_sidebar_resize"))
        .on_drag(|s: &mut Host, d: &mut rune::Drag, tx: &mut Tx| {
            tx.instant();
            match d.phase {
                rune::Phase::Down => d.data = s.prefs.sidebar,
                rune::Phase::Move => s.prefs.sidebar = (d.data + d.dx).clamp(SIDEBAR_MIN, SIDEBAR_MAX).round(),
                rune::Phase::Up if d.cancelled() => s.prefs.sidebar = d.data,
                rune::Phase::Up => s.save_prefs(),
            }
        })
        .on_double_press_tx(|s: &mut Host, tx: &mut Tx| {
            tx.instant();
            s.prefs.sidebar = SIDEBAR;
            s.save_prefs();
        })
}

fn empty_line(p: &Pal, words: &str) -> El {
    el().key("list-empty").px(16.0).pt(16.0).child(text(words.to_owned()).font(style(14.0, 400.0)).color(p.muted))
}

/// The list's top, beside the window's buttons: a field that narrows the list to names, the switch to only unread bots, and a
/// new bot. Settings are in the person's menu and on ⌘,.
fn strip(s: &Host, p: &Pal, leading: f32) -> El {
    let mut top = row().key("sidebar-top").h(TOP_ROW).w_full().pl(leading.max(12.0) + 4.0).pr(10.0).gap(2.0).center_y();
    if let Some(edit) = &s.bot_search {
        let field = text_input(edit, type_::BODY)
            .key("bot-search-input")
            .label(t!("shell_bot_search"))
            .single_line()
            .grow(1.0)
            .min_w(0.0)
            .color(p.text)
            .placeholder(t!("shell_bot_search"), p.faint)
            .on_edit(|s: &mut Host| match &mut s.bot_search {
                Some(edit) => edit,
                None => &mut s.stray_edit,
            })
            .on_input_key(|s: &mut Host, ev: &rune::KeyEvent, _: &mut Tx| {
                if ev.key != rune::Key::Escape {
                    return false;
                }
                s.bot_search = None;
                true
            });
        let pill = row()
            .key("bot-search")
            .h(40.0)
            .grow(1.0)
            .min_w(0.0)
            .pl(14.0)
            .pr(4.0)
            .gap(4.0)
            .radius(20.0)
            .fill(soft(p))
            .center_y()
            .child(field)
            .child(
                icon_button(p, "bot-search-close", &X, t!("shell_search_close"), false)
                    .on_press(|s: &mut Host| s.bot_search = None),
            );
        return top.child(pill);
    }
    top = top
        .window_drag()
        .child(spacer());
    let (unread_on, unread_label) =
        if s.only_unread { (true, t!("shell_unread_all")) } else { (false, t!("shell_unread_only")) };
    top.child(icon_button(p, "bot-search-open", &SEARCH, t!("shell_search"), false).on_press_tx(|s: &mut Host, tx: &mut Tx| {
        s.bot_search = Some(TextEdit::new(""));
        tx.focus("bot-search-input", false);
    }))
    .child(
        icon_button(p, "only-unread", &CIRCLE_DOT, unread_label, unread_on)
            .on_press(|s: &mut Host| s.only_unread = !s.only_unread),
    )
    // A group chat is made here too: its section shows only once there is one.
    .child(icon_button(p, "new-bot", &PLUS, t!("shell_new"), s.screen == panels::Screen::NewBot).on_press(|s: &mut Host| {
        let right = s.prefs.sidebar - 236.0;
        s.menu = Some(ui::OpenMenu { on: ui::MenuFor::New, x: right.max(8.0), y: TOP_ROW - 6.0, sub: false });
    }))
}

/// A bot's row. In a section the person arranges (`spot`), a dragged bot dropped on it goes before it or, on its
/// lower half, before `next`.
fn bot_row(s: &Host, p: &Pal, bot: &Bot, spot: Option<Spot>, next: Option<String>) -> El {
    let selected = match &s.screen {
        panels::Screen::Chat => s.open_bot_id() == Some(bot.id.as_str()),
        panels::Screen::Bot(id) => *id == bot.id,
        panels::Screen::Settings | panels::Screen::NewBot | panels::Screen::Group(_) | panels::Screen::Routine | panels::Screen::Tool(_) => false,
    };
    let chats = s.chats_of(&bot.id);
    let unread = s.bot_unread(&bot.id);
    let working = chats.iter().any(|c| s.store.live(&c.id).is_some() || c.running_turn.is_some());
    let waiting = s.waiting(&bot.id);
    let last = s.bot_last(&bot.id);
    // Tight rows leave out the last message, so more bots fit on a small screen.
    let compact = s.prefs.density == crate::prefs::Density::Compact;
    let side = if compact { 26.0 } else { 38.0 };
    let mut face = el().key("face").w(side).h(side).child(moving_face(s, bot, side, doing(s, &bot.id, working), "row"));
    if bot.manager == Some(true) {
        face = face.child(
            el().key("manager")
                .label(t!("shell_manager"))
                .pin(None, Some(-3.0), Some(-3.0), None)
                .w(16.0)
                .h(16.0)
                .radius(8.0)
                .fill(p.bg_deep)
                .center()
                .child(icon(&SHIELD_CHECK, 12.0).color(hex("#0ea5e9"))),
        );
    }
    if working {
        face = face.child(
            el().key("working")
                .pin(None, None, Some(-2.0), Some(-2.0))
                .w(12.0)
                .h(12.0)
                .radius(6.0)
                .fill(hex("#10b981"))
                .border(2.0, p.bg_deep),
        );
    }
    if bot.paused == Some(true) {
        face = face.child(paused_badge(p, 16.0).pin(Some(-3.0), None, None, Some(-3.0)));
    } else if s.bot_routine_failing(&bot.id) {
        face = face.child(
            el().key("routine-failing")
                .label(t!("shell_routine_failing"))
                .pin(Some(-2.0), None, None, Some(-2.0))
                .w(12.0)
                .h(12.0)
                .radius(6.0)
                .fill(p.danger)
                .border(2.0, p.bg_deep),
        );
    }
    let time = last.map(|m| {
        text(short_time(m.created_at, s.now_ms))
            .font(style(13.0, if unread { 600.0 } else { 400.0 }))
            .color(if unread { p.text } else { p.muted })
    });
    let name = row()
        .key("name-line")
        .w_full()
        .gap(8.0)
        .center_y()
        .child(text(bot.name.clone()).font(style(15.0, 600.0)).color(p.text).truncate().shrink().min_w(0.0))
        .child(spacer())
        .children(time)
        .children((compact && unread).then(|| el().key("unread").w(10.0).h(10.0).radius(5.0).fill(hex("#0ea5e9"))));
    let second = match waiting {
        _ if compact => None,
        Some(card) => Some(
            row()
                .key("preview")
                .w_full()
                .gap(4.0)
                .child(text(t!("shell_reply")).font(style(14.0, 600.0)).color(hex("#f59e0b")))
                .child(text(card_line(card)).font(style(14.0, 400.0)).color(p.muted).truncate().shrink().min_w(0.0)),
        ),
        None => {
            let words = preview(chats.iter().filter(|c| c.from_bot.is_none()).flat_map(|c| s.store.messages(&c.id)))
                .or_else(|| {
                    let about = bot.description.clone().filter(|d| !d.trim().is_empty()).or(bot.instructions.clone());
                    about.map(|i| i.split_whitespace().collect::<Vec<_>>().join(" "))
                })
                .unwrap_or_else(|| t!("shell_no_messages").into());
            let mut line = row().key("preview").w_full().gap(8.0).center_y().child(
                text(words)
                    .font(style(14.0, if unread { 500.0 } else { 400.0 }))
                    .color(if unread { p.text } else { p.muted })
                    .truncate()
                    .shrink()
                    .min_w(0.0)
                    .grow(1.0),
            );
            if unread {
                line = line.child(el().key("unread").w(10.0).h(10.0).radius(5.0).fill(hex("#0ea5e9")));
            }
            Some(line)
        }
    };
    let (id, menu_id) = (bot.id.clone(), bot.id.clone());
    let line = spot.as_ref().and_then(|spot| {
        let at = |before: Option<String>| s.drop_at.as_ref() == Some(&DropAt { spot: spot.clone(), before, whole: false });
        if at(Some(bot.id.clone())) {
            Some(Edge::Before)
        } else if next.is_none() && at(None) {
            Some(Edge::After)
        } else {
            None
        }
    });
    let shown = row()
        .key(format!("bot-{}", bot.id))
        .role("button")
        .label(bot.name.clone())
        .w_full()
        .px(12.0)
        .py(if compact { 4.0 } else { 6.0 })
        .gap(if compact { 10.0 } else { 12.0 })
        .radius(16.0)
        .center_y()
        .fill(if selected { p.layer3 } else { Color::TRANSPARENT })
        .hover(if selected { p.layer3 } else { p.layer2 })
        .child(face)
        .child(col().key("words").grow(1.0).min_w(0.0).gap(1.0).child(name).children(second))
        .on_press(move |s: &mut Host| match s.waiting(&id).map(|c| c.chat.clone()) {
            Some(chat) => s.open_waiting(&chat),
            None => s.open_bot_chat(&id),
        })
        .on_secondary_press(move |s: &mut Host, at: rune::PointerPress, _: &mut Tx| {
            s.menu = Some(ui::OpenMenu::at(ui::MenuFor::Bot(menu_id.clone()), at));
        })
        .opacity(if s.dragging.as_deref() == Some(bot.id.as_str()) { 0.4 } else { 1.0 })
        .children(line.map(|edge| drop_line(p, edge, false)));
    let shown = drag_source(shown, &bot.id);
    match spot {
        Some(spot) => drop_on_item(shown, spot, &bot.id, next, false),
        None => shown,
    }
}

/// Starts a drag of `bot` from `el`, while the list shows everything.
fn drag_source(el: El, bot: &str) -> El {
    let (id, start) = (bot.to_owned(), bot.to_owned());
    el.on_drag_payload(move |s: &Host| s.drag_on().then(|| DragPayload::new(Dragged(id.clone()))))
        .on_payload_drag_start(move |s: &mut Host, _: &DragPayload, _: &mut Tx| s.dragging = Some(start.clone()))
        .on_payload_drag_end(|s: &mut Host, _: rune::PayloadDragOutcome, _: &mut Tx| {
            s.dragging = None;
            s.drop_at = None;
        })
}

/// Where a drop on the bot `bot` in `spot` goes: before it on its first half, before `next` on the other. Tiles
/// split `across`, rows down.
fn drop_before(ev: &PointerEvent, bot: &str, next: &Option<String>, across: bool) -> Option<String> {
    let first = if across { ev.x < ev.w / 2.0 } else { ev.y < ev.h / 2.0 };
    if first { Some(bot.to_owned()) } else { next.clone() }
}

/// Lets `el`, the bot `bot` in `spot`, take a dragged bot before or after it.
fn drop_on_item(el: El, spot: Spot, bot: &str, next: Option<String>, across: bool) -> El {
    let (take, hover, drop) = (spot.clone(), spot.clone(), spot);
    let (bot_h, next_h, bot_d) = (bot.to_owned(), next.clone(), bot.to_owned());
    el.accepts_payload(move |s: &Host, d: &DragPayload| d.downcast_ref::<Dragged>().is_some_and(|d| s.may_put(&d.0, &take)))
        .on_payload_hover(move |s: &mut Host, h: &rune::PayloadHover, _: &mut Tx| {
            if let Some(at) = h.point().filter(|_| !h.left()) {
                let before = drop_before(&at, &bot_h, &next_h, across);
                s.drop_at = Some(DropAt { spot: hover.clone(), before, whole: false });
            }
        })
        .on_payload_drop(move |s: &mut Host, d: &DragPayload, at: PointerEvent, _: &mut Tx| {
            if let Some(d) = d.downcast_ref::<Dragged>() {
                let before = drop_before(&at, &bot_d, &next, across);
                s.put_bot(d.0.clone(), drop.clone(), before);
            }
        })
}

/// Lets a section's box take a dragged bot over its empty part, as its last.
fn drop_on_section(el: El, spot: Spot) -> El {
    let (take, hover, drop) = (spot.clone(), spot.clone(), spot);
    el.accepts_payload(move |s: &Host, d: &DragPayload| d.downcast_ref::<Dragged>().is_some_and(|d| s.may_put(&d.0, &take)))
        .on_payload_hover(move |s: &mut Host, h: &rune::PayloadHover, _: &mut Tx| {
            if !h.left() {
                s.drop_at = Some(DropAt { spot: hover.clone(), before: None, whole: true });
            }
        })
        .on_payload_drop(move |s: &mut Host, d: &DragPayload, _: PointerEvent, _: &mut Tx| {
            if let Some(d) = d.downcast_ref::<Dragged>() {
                s.put_bot(d.0.clone(), drop.clone(), None);
            }
        })
}

/// Over the composer of a paused bot's chat: what is written waits, and a way to resume it for who may.
pub(crate) fn paused_bar(s: &Host, p: &Pal) -> Option<El> {
    let bot = s.store.bots().iter().find(|b| Some(b.id.as_str()) == s.open_bot_id() && b.paused == Some(true))?;
    let id = bot.id.clone();
    let resume = s.can_change(bot).then(|| {
        row()
            .key("paused-resume")
            .role("button")
            .h(28.0)
            .px(10.0)
            .gap(6.0)
            .radius(8.0)
            .center_y()
            .fill(p.layer3)
            .hover(p.layer2)
            .child(icon(&PLAY, 14.0).color(p.text))
            .child(text(t!("shell_resume")).font(style(13.0, 500.0)).color(p.text))
            .on_press(move |s: &mut Host| s.pause_from_list(id.clone(), false))
    });
    Some(
        row()
            .key("paused-bar")
            .mx(16.0)
            .mb(8.0)
            .px(12.0)
            .py(8.0)
            .gap(10.0)
            .radius(12.0)
            .fill(p.layer1)
            .border(1.0, p.border)
            .center_y()
            .child(icon(&PAUSE, 16.0).color(p.muted))
            .child(
                text(t!("shell_paused_note", bot = bot.name))
                    .font(style(13.0, 400.0))
                    .color(p.muted)
                    .grow(1.0)
                    .min_w(0.0),
            )
            .children(resume),
    )
}

/// The lines over the composer for the threads of the open chat: one per thread a bot opened from it, with how it
/// stands and a press to open it; the running ones can be stopped. In a thread's own chat, a line leads back to the
/// chat it came from.
pub(crate) fn threads_bar(s: &Host, p: &Pal) -> Vec<El> {
    let Some(chat) = s.store.chats().iter().find(|c| Some(&c.id) == s.chat.as_ref()) else { return Vec::new() };
    let line = |key: String, mark: &'static Icon, words: String, open: String, stop: Option<String>| {
        let opens = open.clone();
        let stopping = stop.map(|id| {
            row()
                .key(format!("thread-stop-{id}"))
                .role("button")
                .label(t!("shell_thread_stop_label"))
                .h(24.0)
                .px(8.0)
                .gap(4.0)
                .radius(6.0)
                .center_y()
                .fill(p.layer3)
                .hover(p.layer2)
                .child(icon(&SQUARE, 12.0).color(p.text))
                .child(text(t!("shell_stop")).font(style(12.0, 500.0)).color(p.text))
                .on_press(move |s: &mut Host| s.stop_thread(id.clone()))
        });
        row()
            .key(key)
            .mx(16.0)
            .mb(6.0)
            .px(12.0)
            .py(6.0)
            .gap(8.0)
            .radius(10.0)
            .fill(p.layer1)
            .border(1.0, p.border)
            .center_y()
            .child(icon(mark, 14.0).color(p.muted))
            .child(
                row()
                    .key(format!("{}-open", open))
                    .role("button")
                    .label(words.clone())
                    .grow(1.0)
                    .min_w(0.0)
                    .center_y()
                    .child(text(words).font(style(13.0, 400.0)).color(p.text).truncate())
                    .on_press(move |s: &mut Host| s.select(&opens)),
            )
            .children(stopping)
    };
    if let Some(parent) = &chat.thread_of {
        let state = thread_state(chat);
        let stop = chat.running_turn.is_some().then(|| chat.id.clone());
        let words = t!("shell_thread_back", title = chat.title, state = state);
        return vec![line(format!("thread-of-{}", chat.id), &CHEVRON_LEFT, words, parent.clone(), stop)];
    }
    let mut threads: Vec<&Chat> = s.store.chats().iter().filter(|c| c.thread_of.as_deref() == Some(chat.id.as_str())).collect();
    // The ones working first, then the newest; only the last few show.
    threads.reverse();
    threads.sort_by_key(|c| c.running_turn.is_none());
    threads.truncate(4);
    threads
        .into_iter()
        .map(|t| {
            let running = t.running_turn.is_some();
            let words = t!("shell_thread_line", title = t.title, state = thread_state(t));
            let stop = running.then(|| t.id.clone());
            line(format!("thread-{}", t.id), &GIT_BRANCH, words, t.id.clone(), stop)
        })
        .collect()
}

/// How a thread stands, in words: a failed or stopped one is not shown as done.
fn thread_state(chat: &Chat) -> &'static str {
    match (chat.running_turn.is_some(), chat.thread_status) {
        (true, _) => t!("shell_thread_running"),
        (false, Some(protocol::ThreadStatus::Failed)) => t!("shell_thread_failed"),
        (false, Some(protocol::ThreadStatus::Stopped)) => t!("shell_thread_stopped"),
        _ => t!("shell_thread_done"),
    }
}

/// The mark of a paused bot, on the lower left of its face.
fn paused_badge(p: &Pal, side: f32) -> El {
    el().key("paused")
        .label(t!("shell_paused"))
        .w(side)
        .h(side)
        .radius(side / 2.0)
        .fill(p.bg_base)
        .border(1.0, p.border)
        .center()
        .child(icon(&PAUSE, side * 0.6).color(p.muted))
}

/// Which side of a bot a dropped bot would land on.
#[derive(Clone, Copy)]
enum Edge {
    Before,
    /// After the last one.
    After,
}

/// The 2 point line where a dropped bot would go: across a row, or down the side of a face.
fn drop_line(p: &Pal, edge: Edge, down: bool) -> El {
    let line = el().key("drop-line").radius(1.0).fill(p.text);
    match (edge, down) {
        (Edge::Before, true) => line.pin(Some(-3.0), Some(8.0), None, Some(8.0)).w(2.0),
        (Edge::After, true) => line.pin(None, Some(8.0), Some(-3.0), Some(8.0)).w(2.0),
        (Edge::Before, false) => line.pin(Some(8.0), Some(-1.0), Some(8.0), None).h(2.0),
        (Edge::After, false) => line.pin(Some(8.0), None, Some(8.0), Some(-1.0)).h(2.0),
    }
}

/// A dashed box in an empty section, or where pinned faces would be while a bot is dragged.
fn drop_hint(p: &Pal, key: &str, words: &str) -> El {
    el().key(format!("hint-{key}"))
        .mx(8.0)
        .my(4.0)
        .px(12.0)
        .py(12.0)
        .radius(16.0)
        .border(1.0, p.border)
        .border_dash(4.0, 4.0)
        .center()
        .child(text(words.to_owned()).font(style(12.0, 400.0)).color(p.muted))
}

/// Faces per line of the pinned area: 96 points each, 4 apart, in the list's width less its margins.
const TILE_W: f32 = 96.0;

fn tiles_per_line(s: &Host) -> usize {
    (((s.prefs.sidebar - 32.0 + 4.0) / (TILE_W + 4.0)) as usize).max(1)
}

/// The pinned bots as large faces above the sections, centred, a few to a line. With none pinned it shows only
/// while a bot is dragged, as the place to drop it.
fn pinned_area(s: &Host, p: &Pal) -> El {
    let bots = pinned_bots(s);
    let dragging = s.dragging.is_some();
    if bots.is_empty() && !(dragging && s.drag_on()) {
        return el().key("pinned");
    }
    let mut area = col().key("pinned").w_full().py(4.0).px(8.0).gap(4.0);
    if bots.is_empty() {
        area = area.child(drop_hint(p, "pinned", t!("shell_pin_here")));
    } else {
        area = area.center_y();
    }
    let ids: Vec<String> = bots.iter().map(|b| b.id.clone()).collect();
    // The faces stand in a block as wide as its longest line, centred; a short last line starts at its left.
    let per_line = tiles_per_line(s);
    let across = per_line.min(bots.len().max(1));
    let block = across as f32 * TILE_W + (across as f32 - 1.0) * 4.0;
    let mut lines = col().key("pinned-block").w(block).gap(4.0);
    for (n, line) in bots.chunks(per_line).enumerate() {
        let mut tiles = row().key(format!("pinned-line-{n}")).w_full().gap(4.0);
        for (i, bot) in line.iter().enumerate() {
            let at = n * per_line + i;
            tiles = tiles.child(pinned_tile(s, p, bot, ids.get(at + 1).cloned()));
        }
        lines = lines.child(tiles);
    }
    if !bots.is_empty() {
        area = area.child(lines);
    }
    let whole = s.drop_at.as_ref() == Some(&DropAt { spot: Spot::Pinned, before: None, whole: true });
    let area = area.radius(16.0).fill(if whole { p.layer2 } else { Color::TRANSPARENT });
    drop_on_section(area, Spot::Pinned)
}

/// A pinned bot: its face at 68 points with its name under it, the manager's shield at the top right, a dot for an
/// unread answer at the top left and one for a running turn at the bottom right.
fn pinned_tile(s: &Host, p: &Pal, bot: &Bot, next: Option<String>) -> El {
    let selected = match &s.screen {
        panels::Screen::Chat => s.open_bot_id() == Some(bot.id.as_str()),
        panels::Screen::Bot(id) => *id == bot.id,
        _ => false,
    };
    let chats = s.chats_of(&bot.id);
    let unread = s.bot_unread(&bot.id);
    let working = chats.iter().any(|c| s.store.live(&c.id).is_some() || c.running_turn.is_some());
    let mut face = el().key("face").w(68.0).h(68.0).child(moving_face(s, bot, 68.0, doing(s, &bot.id, working), "tile"));
    if unread {
        face = face.child(
            el().key("unread")
                .label(t!("shell_unread_reply"))
                .pin(Some(-2.0), Some(-2.0), None, None)
                .w(10.0)
                .h(10.0)
                .radius(5.0)
                .fill(hex("#0ea5e9"))
                .border(2.0, p.bg_deep),
        );
    }
    if bot.manager == Some(true) {
        face = face.child(
            el().key("manager")
                .label(t!("shell_manager"))
                .pin(None, Some(-4.0), Some(-4.0), None)
                .w(20.0)
                .h(20.0)
                .radius(10.0)
                .fill(p.bg_base)
                .border(1.0, p.border)
                .center()
                .child(icon(&SHIELD_CHECK, 12.0).color(bot_color(bot))),
        );
    }
    if working {
        face = face.child(
            el().key("working")
                .pin(None, None, Some(-2.0), Some(-2.0))
                .w(12.0)
                .h(12.0)
                .radius(6.0)
                .fill(hex("#10b981"))
                .border(2.0, p.bg_deep),
        );
    }
    if bot.paused == Some(true) {
        face = face.child(paused_badge(p, 20.0).pin(Some(-4.0), None, None, Some(-4.0)));
    }
    let at = |before: Option<String>| s.drop_at.as_ref() == Some(&DropAt { spot: Spot::Pinned, before, whole: false });
    let line = if at(Some(bot.id.clone())) {
        Some(Edge::Before)
    } else if next.is_none() && at(None) {
        Some(Edge::After)
    } else {
        None
    };
    let (id, menu_id) = (bot.id.clone(), bot.id.clone());
    let tile = col()
        .key(format!("tile-{}", bot.id))
        .role("button")
        .label(bot.name.clone())
        .w(TILE_W)
        .px(6.0)
        .pt(8.0)
        .pb(6.0)
        .gap(2.0)
        .radius(16.0)
        .center_y()
        .fill(if selected { p.layer3 } else { Color::TRANSPARENT })
        .hover(if selected { p.layer3 } else { p.layer2 })
        .child(face)
        .child(text(bot.name.clone()).font(style(14.0, 500.0)).color(p.text).align(Align::Center).truncate().w_full())
        .on_press(move |s: &mut Host| match s.waiting(&id).map(|c| c.chat.clone()) {
            Some(chat) => s.open_waiting(&chat),
            None => s.open_bot_chat(&id),
        })
        .on_secondary_press(move |s: &mut Host, at: rune::PointerPress, _: &mut Tx| {
            s.menu = Some(ui::OpenMenu::at(ui::MenuFor::Bot(menu_id.clone()), at));
        })
        .opacity(if s.dragging.as_deref() == Some(bot.id.as_str()) { 0.4 } else { 1.0 })
        .children(line.map(|edge| drop_line(p, edge, true)));
    drop_on_item(drag_source(tile, &bot.id), Spot::Pinned, &bot.id, next, true)
}

fn card_line(card: &protocol::Card) -> String {
    match &card.spec {
        protocol::CardSpec::Question { questions } => questions.first().map(|q| q.question.clone()).unwrap_or_default(),
        protocol::CardSpec::Form { title, .. } => title.clone(),
        _ => String::new(),
    }
}

/// Who is signed in and their role here, at the foot of the list; it opens a menu with the servers, the profile
/// and the settings. Before a server has answered it still shows, under that server's name, so a server that
/// never answers can be left from its menu.
fn person(s: &Host, p: &Pal) -> El {
    let here = s.open == crate::servers::Open::Here;
    let (name, initials, under) = match &s.me {
        Some(me) => {
            let initials: String =
                me.name.split_whitespace().filter_map(|w| w.chars().next()).take(2).collect::<String>().to_uppercase();
            let role = s.people.iter().find(|x| x.id == me.id).map(|x| match x.role {
                protocol::account::Role::Owner => t!("shell_role_owner"),
                protocol::account::Role::Admin => t!("shell_role_admin"),
                _ => t!("shell_role_member"),
            });
            // Until the server answers, the line under the name says so instead of the role; on another
            // computer's server it names that server too.
            let under = match (s.connected, role) {
                (false, _) => Some(t!("shell_connecting").to_owned()),
                (true, Some(role)) if !here => Some(t!("shell_role_server", role = role, server = s.server_name(&s.open))),
                (true, None) if !here => Some(s.server_name(&s.open)),
                (true, role) => role.map(str::to_owned),
            };
            (me.name.clone(), initials, under)
        }
        None => (s.server_name(&s.open), "…".to_owned(), Some(t!("shell_connecting").to_owned())),
    };
    let face = el()
        .key("initials")
        .w(36.0)
        .h(36.0)
        .radius(18.0)
        .fill(p.layer3)
        .center()
        .child(text(initials).font(style(14.0, 600.0)).color(p.text))
        .child(
            el().key("presence")
                .pin(None, None, Some(-2.0), Some(-2.0))
                .w(10.0)
                .h(10.0)
                .radius(5.0)
                .fill(if s.connected { hex("#10b981") } else { hex("#f59e0b") })
                .border(2.0, p.bg_deep),
        );
    el().key("person-box").w_full().px(8.0).pb(8.0).pt(2.0).child(
        row()
            .key("person")
            .role("button")
            .label(t!("shell_account"))
            .w_full()
            .px(6.0)
            .py(6.0)
            .gap(10.0)
            .radius(16.0)
            .center_y()
            .fill(if s.account_menu { soft(p) } else { Color::TRANSPARENT })
            .hover(soft(p))
            .child(face)
            .child(
                col()
                    .key("who")
                    .grow(1.0)
                    .min_w(0.0)
                    .child(text(name).font(style(14.0, 500.0)).color(p.text).truncate())
                    .children(under.map(|r| text(r).font(style(13.0, 400.0)).color(p.muted).truncate())),
            )
            .child(icon(&CHEVRONS_UP_DOWN, 16.0).color(p.muted))
            .on_press(|s: &mut Host| {
                s.account_menu = !s.account_menu;
                if s.account_menu {
                    s.check_here();
                }
            }),
    )
}

/// The person's menu above their row: the servers, then the profile and the settings.
pub fn account_menu(s: &Host, p: &Pal) -> Option<El> {
    if !s.account_menu {
        return None;
    }
    let item = |key: &str, what: &'static Icon, label: &str, keys: Option<&str>| {
        row()
            .key(key.to_owned())
            .role("button")
            .label(label.to_owned())
            .w_full()
            .h(36.0)
            .px(10.0)
            .gap(10.0)
            .radius(10.0)
            .center_y()
            .hover(p.layer3)
            .child(icon(what, 16.0).color(p.text))
            .child(text(label.to_owned()).font(style(14.0, 500.0)).color(p.text).grow(1.0))
            .children(keys.map(|k| text(k.to_owned()).font(style(13.0, 400.0)).color(p.muted)))
    };
    // The servers first, so moving to another one is two presses from anywhere, the open one ticked.
    use crate::servers::Open;
    let server = |which: Open, what: &'static Icon, label: String| {
        let open = which == s.open;
        let key = match &which {
            Open::Here => "account-server-here".to_owned(),
            Open::Remote(id) => format!("account-server-{id}"),
            Open::Given => "account-server-given".to_owned(),
        };
        let line = row()
            .key(key)
            .role("button")
            .label(label.clone())
            .w_full()
            .h(36.0)
            .px(10.0)
            .gap(10.0)
            .radius(10.0)
            .center_y()
            .hover(p.layer3)
            .child(icon(what, 16.0).color(p.text))
            .child(text(label).font(style(14.0, 500.0)).color(p.text).truncate().grow(1.0).min_w(0.0))
            .children(open.then(|| icon(&CHECK, 16.0).color(p.text)));
        if open { line.on_press(|s: &mut Host| s.account_menu = false) } else { line.on_press(move |s: &mut Host| s.open_server(which.clone())) }
    };
    let mut menu = col()
        .key("account-list")
        .w(s.prefs.sidebar - 16.0)
        .padding(6.0)
        .gap(2.0)
        .radius(16.0)
        .fill(p.layer1)
        .border(1.0, p.border)
        .child(
            row()
                .key("account-servers-head")
                .w_full()
                .px(10.0)
                .pt(4.0)
                .pb(2.0)
                .child(text(if s.switching { t!("shell_server_opening") } else { t!("shell_servers") }).font(style(12.0, 500.0)).color(p.muted)),
        )
        // This computer's server only while it runs, or while the window is on it: a stopped one is started again from
        // Settings > Bağlantı, where its row stays.
        .children((s.open == Open::Here || s.settings.here_running == Some(true)).then(|| server(Open::Here, &MONITOR, t!("shell_this_computer").into())));
    if s.open == Open::Given {
        menu = menu.child(server(Open::Given, &SERVER, s.server_name(&Open::Given)));
    }
    for r in &s.servers.remotes {
        menu = menu.child(server(Open::Remote(r.id.clone()), &SERVER, r.name.clone()));
    }
    let menu = menu
        .child(item("account-server-add", &PLUS, t!("shell_server_add"), None).on_press(|s: &mut Host| {
            s.account_menu = false;
            s.open_settings();
            s.open_tab(panels::Tab::Connection);
            s.open_server_form();
        }))
        .child(el().key("account-rule").w_full().h(1.0).my(4.0).fill(p.border_muted))
        .child(item("account-profile", &USER_ROUND, t!("shell_profile"), None).on_press(|s: &mut Host| {
            s.account_menu = false;
            s.open_settings();
            s.open_tab(panels::Tab::Profile);
        }))
        .child(item("account-settings", &SETTINGS, t!("shell_settings"), Some("⌘,")).on_press(|s: &mut Host| {
            s.account_menu = false;
            s.open_settings();
        }))
        .on_press(|_: &mut Host| {});
    let scrim = el()
        .key("account-scrim")
        .pin(Some(0.0), Some(0.0), Some(0.0), Some(0.0))
        .on_press(|s: &mut Host| s.account_menu = false);
    Some(scrim.child(el().key("account-place").pin(Some(8.0), None, None, Some(68.0)).child(menu)))
}

// ---------------------------------------------------------------------------------------------------------------
// The chat's header and its menu of the bot's chats

pub fn header(s: &Host, p: &Pal) -> El {
    let bot = s.open_bot_id().and_then(|id| s.store.bots().iter().find(|b| b.id == id));
    let chat = s.chat.as_deref().and_then(|c| s.store.chats().iter().find(|x| x.id == c));
    // Three columns: the two sides share what is left equally, so the bot's chip stays in the middle.
    let mut left = row().key("head-left").grow(1.0).w(0.0).min_w(0.0).gap(8.0).center_y();
    if !s.connected {
        left = left.child(text(t!("shell_connecting")).font(style(13.0, 400.0)).color(p.muted));
    }
    // How much of the Claude plan is used, in the side that is otherwise empty, so the model's name keeps its room.
    if let Some(bot) = bot.filter(|_| s.connected) {
        left = left.children(crate::plan_meter::chip(s, p, bot));
    }
    let mut middle = row().key("head-middle").min_w(0.0).shrink().center_y();
    let group = group::open(s);
    if let Some(chat) = group {
        middle = middle.child(group::chip(s, p, chat));
    }
    let pair = crate::chat_marks::pair_chip(s, p);
    let between = pair.is_some();
    middle = middle.children(pair);
    if let Some(bot) = bot.filter(|_| !between) {
        // Only the bot's name: the chat's title is in the menu the chip opens, and beside the name it crowded the
        // centre and read as part of it.
        let mark = chat.and_then(|c| c.icon.clone());
        middle = middle.child(
            row()
                .key("bot-chip")
                .role("button")
                .label(t!("shell_bot_chats", bot = bot.name))
                .h(40.0)
                .min_w(0.0)
                .shrink()
                .pl(6.0)
                .pr(12.0)
                .gap(8.0)
                .radius(20.0)
                .center_y()
                .fill(if s.chats_menu { p.layer3 } else { p.layer1 })
                .border(1.0, p.border)
                .hover(p.layer2)
                .child(moving_face(s, bot, 28.0, doing(s, &bot.id, bot_working(s, &bot.id)), "header"))
                .child(text(bot.name.clone()).font(style(15.0, 600.0)).color(p.text).truncate().shrink().min_w(0.0))
                .children(mark.map(|m| text(m).font(style(15.0, 400.0))))
                .child(icon(&CHEVRON_DOWN, 16.0).color(p.muted))
                .on_press(|s: &mut Host| {
                    let open = !s.chats_menu;
                    s.close_chats_menu();
                    s.chats_menu = open;
                }),
        );
    }
    let mut right = row().key("head-right").grow(1.0).w(0.0).min_w(0.0).gap(8.0).center_y().child(spacer());
    // Find in the chat takes the model's place while it is open.
    let finding = s.find.is_open();
    right = right.children(opencode_feature_find::bar(s, p).map(|b| b.key("find-bar").w(300.0).shrink().min_w(0.0)));
    if let Some(bot) = bot.filter(|_| !finding && group.is_none()) {
        // The model's own name, without its provider, so it fits beside the centred chip; pressed, it opens the
        // model menu.
        let model = crate::models::label(s, bot);
        let picked = bot.clone();
        let open = s.model_menu.is_some();
        right = right.child(
            row()
                .key("model")
                .role("button")
                .label(t!("shell_change_model"))
                .h(36.0)
                .min_w(0.0)
                .shrink()
                .pl(12.0)
                .pr(8.0)
                .gap(4.0)
                .radius(18.0)
                .center_y()
                .fill(if open { p.layer3 } else { p.layer1 })
                .border(1.0, p.border)
                .hover(p.layer2)
                .child(text(model).font(style(14.0, 500.0)).color(p.text).truncate().shrink().min_w(0.0))
                .child(icon(&CHEVRON_DOWN, 16.0).color(p.muted))
                .on_press_tx(move |s: &mut Host, tx: &mut Tx| {
                    if s.model_menu.take().is_none() {
                        s.open_model_menu(&picked);
                        tx.focus("model-search", false);
                    }
                }),
        );
    }
    if !finding {
        right = right.child(
            icon_button(p, "find-toggle", &SEARCH, t!("shell_find_in_chat"), false)
                .on_press_tx(|s: &mut Host, tx: &mut Tx| opencode_feature_find::open(s, tx)),
        );
    }
    right = right.child(
        icon_button(p, "panel-toggle", &PANEL_RIGHT, t!("shell_bot_panel"), s.panel_open)
            .on_press(|s: &mut Host| s.panel_open = !s.panel_open),
    );
    row()
        .key("chat-header")
        .w_full()
        .h(TOP_ROW)
        .px(16.0)
        .gap(8.0)
        .center_y()
        .window_drag()
        .child(left)
        .child(middle)
        .child(right)
}

// ---------------------------------------------------------------------------------------------------------------
// The right column: the bot's panel

/// A chat with nothing said in it yet: the bot's face, its name, and what it does or how to begin. `None` once the
/// chat has a message, or while its transcript is still loading, so a full chat never flashes empty.
pub fn empty_chat(s: &Host, p: &Pal, chat: &str) -> Option<El> {
    let empty = session_view::TimelineHost::with_transcript(s, chat, |t| t.messages.is_empty())?;
    if !empty {
        return None;
    }
    let bot = s.store.bots().iter().find(|b| Some(b.id.as_str()) == s.open_bot_id())?;
    let hint = bot
        .description
        .clone()
        .filter(|d| !d.trim().is_empty())
        .unwrap_or_else(|| t!("shell_empty_start").into());
    Some(
        col()
            .key("empty-chat")
            .w_full()
            .grow(1.0)
            .min_h(0.0)
            .items_center()
            .gap(12.0)
            .pt(96.0)
            .px(24.0)
            .child(moving_face(s, bot, 72.0, Doing::Idle, "empty"))
            .child(
                col()
                    .key("empty-words")
                    .max_w(448.0)
                    .items_center()
                    .gap(4.0)
                    .child(text(bot.name.clone()).font(style(20.0, 600.0)).color(p.text))
                    .child(text(hint).font(style(14.0, 400.0)).color(p.muted).wrap().align(rune::Align::Center)),
            )
            .children(crate::first_steps::card(s, p)),
    )
}

/// Laid over the chat while files from another app are dragged over it, to say they may be let go there.
pub fn drop_overlay(p: &Pal) -> El {
    el().key("drop-over")
        .pin(Some(12.0), Some(12.0), Some(12.0), Some(12.0))
        .radius(24.0)
        .border(2.0, p.accent.alpha(0.5))
        .fill(p.bg_base.alpha(0.85))
        .center()
        .child(text(t!("shell_drop_files")).font(style(16.0, 500.0)).color(p.text))
}

/// A line the chat draws between messages (`transcript`'s marks): the day over a message, or where the new ones
/// start. Anything else is not one of these.
pub fn divider(p: &Pal, body: &str) -> Option<El> {
    let mark = body.strip_prefix(session_view::HOST_PART)?;
    if let Some(day) = mark.strip_prefix("day:") {
        return Some(
            row()
                .key("day-chip")
                .w_full()
                .py(8.0)
                .center()
                .role("separator")
                .label(day.to_owned())
                .child(text(day.to_owned()).font(style(12.0, 400.0)).color(p.muted)),
        );
    }
    if mark != "new" {
        return None;
    }
    let sky = hex("#0ea5e9");
    let rule = |key: &'static str| el().key(key).h(1.0).grow(1.0).fill(sky.alpha(0.4));
    Some(
        row()
            .key("first-new")
            .w_full()
            .gap(12.0)
            .center_y()
            .role("separator")
            .label(t!("shell_new_messages"))
            .child(rule("rule-before"))
            .child(text(t!("shell_new_messages")).font(style(12.0, 500.0)).color(sky))
            .child(rule("rule-after")),
    )
}

/// A quiet card in the panel: a wash of the text's colour, so it stands off the column in either theme.
pub(crate) fn soft(p: &Pal) -> Color {
    p.text.alpha(0.06)
}

/// An on/off switch: the knob's side says the state at a glance.
pub(crate) fn switch(p: &Pal, key: &str, on: bool) -> El {
    // On, the track takes the text's colour and the knob the page's; off, a quiet track and a light knob.
    let knob = el().key("knob").w(16.0).h(16.0).radius(8.0).fill(if on { p.bg_base } else { Color::WHITE });
    let track = row()
        .key(key.to_owned())
        .role("switch")
        .label(if on { t!("shell_on") } else { t!("shell_off") })
        .w(32.0)
        .h(18.0)
        .px(1.0)
        .radius(9.0)
        .center_y()
        .fill(if on { p.text } else { p.text.alpha(0.18) });
    if on { track.child(spacer()).child(knob) } else { track.child(knob).child(spacer()) }
}

#[cfg(test)]
mod tests {
    use super::{chat_to_open, day_label, next_when, preview, short_time};
    use protocol::{Author, Chat, ChatMessage, MessageStatus, Part};

    #[test]
    fn opening_a_bot_shows_the_chat_with_unread_words_else_its_main_one() {
        let main = Chat { id: "main".into(), ..Default::default() };
        let routine = Chat { id: "routine".into(), routine: Some("r".into()), ..Default::default() };
        let chats = [&routine, &main];
        assert_eq!(chat_to_open(&chats, |c| c == "routine", 0).as_deref(), Some("routine"));
        assert_eq!(chat_to_open(&chats, |_| false, 0).as_deref(), Some("main"));
        // With no chat of the person's own, a new one is made rather than a routine's or another bot's opened.
        assert_eq!(chat_to_open(&[&routine], |_| false, 0), None);
        let between = Chat { id: "between".into(), from_bot: Some("b2".into()), ..Default::default() };
        assert_eq!(chat_to_open(&[&between], |_| true, 0), None, "another bot's unread words do not open its chat");
        assert_eq!(chat_to_open(&[], |_| true, 0), None);
    }

    #[test]
    fn opening_a_bot_passes_over_its_chats_put_away_unless_something_new_is_in_them() {
        let archived = Chat { id: "archived".into(), archived: true, ..Default::default() };
        let snoozed = Chat { id: "snoozed".into(), snoozed_until: Some(100), ..Default::default() };
        let older = Chat { id: "older".into(), ..Default::default() };
        let chats = [&archived, &snoozed, &older];
        assert_eq!(chat_to_open(&chats, |_| false, 50).as_deref(), Some("older"));
        assert_eq!(chat_to_open(&chats, |c| c == "archived", 50).as_deref(), Some("archived"), "the dot leads to its words");
        assert_eq!(chat_to_open(&chats[..2], |_| false, 50).as_deref(), Some("archived"), "all put away: the latest");
    }

    fn message(at: i64, text: &str, status: MessageStatus, error: Option<&str>) -> ChatMessage {
        ChatMessage {
            id: format!("m{at}"),
            chat: "c".into(),
            author: Author::Bot { id: "b".into(), name: "Bot".into() },
            parts: if text.is_empty() { vec![] } else { vec![Part::Text { text: text.into() }] },
            created_at: at,
            turn: Some("t".into()),
            client_nonce: None,
            status,
            error: error.map(Into::into),
            reaction: None,
            reply_to: None,
            event: None,
        }
    }

    #[test]
    fn a_row_says_why_the_last_turn_failed_or_the_last_words_before_an_empty_answer() {
        crate::text::for_tests();
        let asked = message(1, "Merhaba", MessageStatus::Done, None);
        let failed = message(2, "", MessageStatus::Failed, Some("Not logged in\n· Please run /login"));
        assert_eq!(preview([&asked, &failed]).as_deref(), Some("Hata: Not logged in · Please run /login"));
        let stopped = message(3, "", MessageStatus::Stopped, None);
        assert_eq!(preview([&stopped, &asked]).as_deref(), Some("Merhaba"));
        assert_eq!(preview([&stopped]), None);
        // A line of what happened is passed over for the words before it.
        let mut line = message(4, "Message sent to Deneme", MessageStatus::Done, None);
        line.author = Author::System;
        line.event = Some(protocol::ChatEvent::BotMessage { bot: "d".into(), chat: "x".into(), sent: true });
        assert_eq!(preview([&asked, &line]).as_deref(), Some("Merhaba"));
    }

    #[test]
    fn a_row_shows_the_hour_today_the_weekday_this_week_and_the_date_before() {
        crate::text::for_tests();
        // 2026-12-04 12:00 UTC is a Friday.
        let now = 1_796_385_600_000;
        let t = rune::LocalTime::at(now - 3_600_000);
        assert_eq!(short_time(now - 3_600_000, now), format!("{:02}:{:02}", t.hour, t.minute));
        assert_eq!(short_time(now - 2 * 86_400_000, now), "Çar");
        let old = rune::LocalTime::at(now - 10 * 86_400_000);
        assert_eq!(short_time(now - 10 * 86_400_000, now), format!("{:02}.{:02}", old.day, old.month));
    }

    #[test]
    fn a_coming_run_says_today_tomorrow_the_weekday_or_the_date() {
        crate::text::for_tests();
        // 2026-12-04 12:00 UTC is a Friday, and half an hour later still the same day, from UTC−12 to UTC+11.
        let now = 1_796_385_600_000;
        let clock = |ms: i64| {
            let t = rune::LocalTime::at(ms);
            format!("{:02}:{:02}", t.hour, t.minute)
        };
        let hour = 3_600_000;
        let day = 24 * hour;
        assert_eq!(next_when(now + hour / 2, now), format!("bugün {}", clock(now + hour / 2)));
        assert_eq!(next_when(now + day, now), format!("yarın {}", clock(now + day)));
        assert_eq!(next_when(now + 3 * day, now), format!("Pazartesi {}", clock(now + 3 * day)));
        let far = rune::LocalTime::at(now + 10 * day);
        assert_eq!(next_when(now + 10 * day, now), format!("{} Aralık {}", far.day, clock(now + 10 * day)));
    }

    #[test]
    fn a_message_is_dated_by_how_long_ago_it_came() {
        crate::text::for_tests();
        let now = 1_796_000_000_000; // 2026-11-29, a Sunday
        let t = rune::LocalTime::at(now);
        let clock = format!("{:02}:{:02}", t.hour, t.minute);
        assert_eq!(day_label(now, now), format!("Bugün {clock}"));
        assert_eq!(day_label(now - 86_400_000, now), format!("Dün {clock}"));
        let week = rune::LocalTime::at(now - 3 * 86_400_000);
        assert!(day_label(now - 3 * 86_400_000, now).ends_with(&format!("{:02}:{:02}", week.hour, week.minute)));
        let old = rune::LocalTime::at(now - 400 * 86_400_000);
        assert!(day_label(now - 400 * 86_400_000, now).contains(&old.year.to_string()), "another year names it");
    }
}
lucide!(BOT, "lb-bot", r#"<path d="M12 8V4H8"/><rect width="16" height="12" x="4" y="8" rx="2"/><path d="M2 14h2"/><path d="M20 14h2"/><path d="M15 13v2"/><path d="M9 13v2"/>"#);
lucide!(BELL, "lb-bell", r#"<path d="M10.268 21a2 2 0 0 0 3.464 0"/><path d="M3.262 15.326A1 1 0 0 0 4 17h16a1 1 0 0 0 .74-1.673C19.41 13.956 18 12.499 18 8A6 6 0 0 0 6 8c0 4.499-1.411 5.956-2.738 7.326"/>"#);
lucide!(SCROLL_TEXT, "lb-scroll-text", r#"<path d="M15 12h-5"/><path d="M15 8h-5"/><path d="M19 17V5a2 2 0 0 0-2-2H4"/><path d="M8 21h12a2 2 0 0 0 2-2v-1a1 1 0 0 0-1-1H11a1 1 0 0 0-1 1v1a2 2 0 1 1-4 0V5a2 2 0 1 0-4 0v2a1 1 0 0 0 1 1h3"/>"#);
lucide!(ELLIPSIS, "lb-ellipsis", r#"<circle cx="12" cy="12" r="1"/><circle cx="19" cy="12" r="1"/><circle cx="5" cy="12" r="1"/>"#);
lucide!(LIST, "lb-list", r#"<path d="M3 5h.01"/><path d="M3 12h.01"/><path d="M3 19h.01"/><path d="M8 5h13"/><path d="M8 12h13"/><path d="M8 19h13"/>"#);
lucide!(WORKFLOW, "lb-workflow", r#"<rect width="8" height="8" x="3" y="3" rx="2"/><path d="M7 11v4a2 2 0 0 0 2 2h4"/><rect width="8" height="8" x="13" y="13" rx="2"/>"#);
lucide!(MINUS, "lb-minus", r#"<path d="M5 12h14"/>"#);
lucide!(SCAN, "lb-scan", r#"<path d="M3 7V5a2 2 0 0 1 2-2h2"/><path d="M17 3h2a2 2 0 0 1 2 2v2"/><path d="M21 17v2a2 2 0 0 1-2 2h-2"/><path d="M7 21H5a2 2 0 0 1-2-2v-2"/>"#);
lucide!(COPY, "lb-copy", r#"<rect width="14" height="14" x="8" y="8" rx="2" ry="2"/><path d="M4 16c-1.1 0-2-.9-2-2V4c0-1.1.9-2 2-2h10c1.1 0 2 .9 2 2"/>"#);
lucide!(
    BRACES,
    "lb-braces",
    r#"<path d="M8 3H7a2 2 0 0 0-2 2v5a2 2 0 0 1-2 2 2 2 0 0 1 2 2v5c0 1.1.9 2 2 2h1"/><path d="M16 21h1a2 2 0 0 0 2-2v-5c0-1.1.9-2 2-2a2 2 0 0 1-2-2V5a2 2 0 0 0-2-2h-1"/>"#
);
lucide!(
    WEBHOOK,
    "lb-webhook",
    r#"<path d="M18 16.98h-5.99c-1.1 0-1.95.94-2.48 1.9A4 4 0 0 1 2 17c.01-.7.2-1.4.57-2"/><path d="m6 17 3.13-5.78c.53-.97.1-2.18-.5-3.1a4 4 0 1 1 6.89-4.06"/><path d="m12 6 3.13 5.73C15.66 12.7 16.9 13 18 13a4 4 0 0 1 0 8"/>"#
);
lucide!(TERMINAL, "lb-terminal", r#"<path d="M12 19h8"/><path d="m4 17 6-6-6-6"/>"#);
lucide!(CALENDAR, "lb-calendar", r#"<path d="M8 2v4"/><path d="M16 2v4"/><rect width="18" height="18" x="3" y="4" rx="2"/><path d="M3 10h18"/>"#);
lucide!(
    FLASK,
    "lb-flask-conical",
    r#"<path d="M14 2v6a2 2 0 0 0 .245.96l5.51 10.08A2 2 0 0 1 18 22H6a2 2 0 0 1-1.755-2.96l5.51-10.08A2 2 0 0 0 10 8V2"/><path d="M6.453 15h11.094"/><path d="M8.5 2h7"/>"#
);
lucide!(MAXIMIZE, "lb-maximize-2", r#"<path d="M15 3h6v6"/><path d="m21 3-7 7"/><path d="m3 21 7-7"/><path d="M9 21H3v-6"/>"#);
lucide!(MINIMIZE, "lb-minimize-2", r#"<path d="m14 10 7-7"/><path d="M20 10h-6V4"/><path d="m3 21 7-7"/><path d="M4 14h6v6"/>"#);
lucide!(
    STICKY_NOTE,
    "lb-sticky-note",
    r#"<path d="M21 9a2.4 2.4 0 0 0-.706-1.706l-3.588-3.588A2.4 2.4 0 0 0 15 3H5a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h14a2 2 0 0 0 2-2z"/><path d="M15 3v5a1 1 0 0 0 1 1h5"/>"#
);
lucide!(
    MAP,
    "lb-map",
    r#"<path d="M14.106 5.553a2 2 0 0 0 1.788 0l3.659-1.83A1 1 0 0 1 21 4.619v12.764a1 1 0 0 1-.553.894l-4.553 2.277a2 2 0 0 1-1.788 0l-4.212-2.106a2 2 0 0 0-1.788 0l-3.659 1.83A1 1 0 0 1 3 19.381V6.618a1 1 0 0 1 .553-.894l4.553-2.277a2 2 0 0 1 1.788 0z"/><path d="M15 5.764v15"/><path d="M9 3.236v15"/>"#
);
lucide!(CREDIT_CARD, "lb-credit-card", r#"<rect width="20" height="14" x="2" y="5" rx="2"/><line x1="2" x2="22" y1="10" y2="10"/>"#);
lucide!(
    FILE_UP,
    "lb-file-up",
    r#"<path d="M15 2H6a2 2 0 0 0-2 2v16a2 2 0 0 0 2 2h12a2 2 0 0 0 2-2V7Z"/><path d="M14 2v4a2 2 0 0 0 2 2h4"/><path d="M12 12v6"/><path d="m15 15-3-3-3 3"/>"#
);
lucide!(
    NETWORK,
    "lb-network",
    r#"<rect x="16" y="16" width="6" height="6" rx="1"/><rect x="2" y="16" width="6" height="6" rx="1"/><rect x="9" y="2" width="6" height="6" rx="1"/><path d="M5 16v-3a1 1 0 0 1 1-1h12a1 1 0 0 1 1 1v3"/><path d="M12 12V8"/>"#
);
