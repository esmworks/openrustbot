//! The bots' faces: flat outlines with two pill eyes, how they move while a bot works, their colours, and the
//! avatars and icon buttons drawn from them.

use super::*;

/// An object face: its outline in a 0 0 100 100 box, and its eyes' middle, spacing and size.
pub(super) struct Face {
    id: &'static str,
    path: &'static str,
    eyes: (f32, f32, f32, f32),
}

pub(super) const FACES: &[Face] = &[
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
        path: "M40.5 19.6Q50 8 59.5 19.6L62 22.7Q67.6 29.7 76 33L79.8 34.4Q93.7 39.8 85.6 52.4L83.4 55.7Q78.5 63.3 78.1 72.3L77.8 76.2Q77 91.2 62.5 87.3L58.7 86.3Q50 84 41.3 86.3L37.5 87.3Q23 91.2 22.2 76.2L21.9 72.3Q21.5 63.3 16.6 55.7L14.4 52.4Q6.3 39.8 20.2 34.4L24 33Q32.4 29.7 38 22.7Z",
        eyes: (50.0, 55.0, 14.0, 1.05),
    },
    Face {
        id: "chat",
        path: "M30 16H70A18 18 0 0 1 88 34V52A18 18 0 0 1 70 70H30A18 18 0 0 1 12 52V34A18 18 0 0 1 30 16ZM60 66L74 66L80 86L77 88Z",
        eyes: (50.0, 43.0, 18.0, 1.2),
    },
    Face {
        id: "clover",
        path: "M50 18A23 23 0 1 1 82 50A23 23 0 1 1 50 82A23 23 0 1 1 18 50A23 23 0 1 1 50 18Z",
        eyes: (50.0, 50.0, 18.0, 1.15),
    },
    Face {
        id: "flower",
        path: "M50 26A24 24 0 0 1 50 74A24 24 0 0 1 50 26ZM50 7A17 17 0 0 1 50 41A17 17 0 0 1 50 7ZM74.7 25A17 17 0 0 1 74.7 59A17 17 0 0 1 74.7 25ZM65.3 54A17 17 0 0 1 65.3 88A17 17 0 0 1 65.3 54ZM34.7 54A17 17 0 0 1 34.7 88A17 17 0 0 1 34.7 54ZM25.3 25A17 17 0 0 1 25.3 59A17 17 0 0 1 25.3 25Z",
        eyes: (50.0, 50.0, 16.0, 1.1),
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
];

/// Whether one of the bot's chats has a turn running.
pub(super) fn bot_working(s: &Host, bot: &str) -> bool {
    s.chats_of(bot).iter().any(|c| s.store.live(&c.id).is_some() || c.running_turn.is_some())
}

/// A bot's face where it stands for the bot itself: it moves while the window is in front.
pub(super) fn moving_face(s: &Host, bot: &Bot, size: f32, doing: Doing, place: &str) -> El {
    acting(bot, size, doing, s.window_focused, place)
}

/// How a bot's face moves: as it does what its turn is at while one runs (`doing::face`), glad for a moment once it has
/// answered, else at rest.
pub(super) fn doing(s: &Host, bot: &str, working: bool) -> Doing {
    crate::doing::face(s, bot, working)
}

/// The face leading the line under a turn in `chat`, large enough to watch it work, doing what that turn is at.
pub(crate) fn working_face(s: &Host, bot: &Bot, chat: &str) -> El {
    moving_face(s, bot, 28.0, crate::doing::face_in(s, &bot.id, chat), "status")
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

/// An eye's size at a face's scale 1, in its 100 by 100 box, and how much wider apart than its spacing the eyes sit:
/// big eyes, about a fifth of the face high, so a face reads at a glance and a change in them shows.
pub(super) const EYE_W: f32 = 7.5;
pub(super) const EYE_H: f32 = 19.0;
pub(super) const EYE_APART: f32 = 1.4;

pub(super) fn eyes_of(face: &Face) -> Eyes {
    let (x, y, spacing, scale) = face.eyes;
    Eyes { x, y, spacing: spacing * EYE_APART, w: EYE_W * scale, h: EYE_H * scale }
}

/// A drawing made once and kept for the run of the app.
pub(super) fn made_icon(name: String, body: String) -> &'static Icon {
    static MADE: OnceLock<Mutex<HashMap<String, &'static Icon>>> = OnceLock::new();
    let mut made = MADE.get_or_init(Default::default).lock().unwrap_or_else(|e| e.into_inner());
    made.entry(name.clone()).or_insert_with(|| {
        let name: &'static str = Box::leak(name.into_boxed_str());
        Box::leak(Box::new(Icon { name, view: 100.0, body: Box::leak(body.into_boxed_str()) }))
    })
}

/// The face by its id; one that is not known gets the first.
#[expect(clippy::indexing_slicing, reason = "FACES is a constant list that is not empty")]
pub(super) fn face_of(id: &str) -> &'static Face {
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
    // Nearly twice as wide as the open eye and bold, its ends a little below the eye's middle, bowed gently up.
    let (half, base, peak, stroke) = (w * 0.9, y + h * 0.12, y - h * 0.32, w * 0.7);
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
        _ => crate::botpage::picture::face(bot.avatar.as_deref().map(str::trim), size, color),
    }
}

pub(super) fn icon_button(p: &Pal, key: &str, what: &'static Icon, label: &str, on: bool) -> El {
    el().key(key.to_owned())
        .role("button")
        .label(label.to_owned())
        .w(40.0)
        .h(40.0)
        .radius(20.0)
        .center()
        .fill(if on { soft(p) } else { Color::TRANSPARENT })
        .hover(soft(p))
        .child(along_line(what, 20.0).color(p.text))
}

/// An icon that turns with the window's direction where it points along the line, as the way back does; any other
/// keeps its drawing.
pub(crate) fn along_line(what: &'static Icon, size: f32) -> El {
    let shown = icon(what, size);
    let points = [&CHEVRON_LEFT, &CHEVRON_RIGHT, &PANEL_RIGHT, &REPLY].iter().any(|i| i.name == what.name);
    if points { shown.mirror_in_rtl() } else { shown }
}
