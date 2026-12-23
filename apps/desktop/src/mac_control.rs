//! A bot's step on this Mac's screen: a click, typing, a key, scrolling or a drag, sent to the system as the mouse and
//! keyboard would send it, and the main display's picture afterwards. The picture is the display at its size in
//! points, made smaller to `THIS_MAC_PICTURE_MAX` on its longest side, and a step's places are in that picture, so a
//! place is the picture's pixel over its scale.
//!
//! Seeing the screen needs the Screen Recording permission and moving the mouse the Accessibility one; a step without
//! them asks the system to ask the person, and tells the bot it cannot yet. Elsewhere than on a Mac every step fails.

use protocol::computer::MacStep;
use std::sync::RwLock;

/// The bots that may use the screen now; a step under way of any other stops at its next event.
static ALLOWED: RwLock<Vec<String>> = RwLock::new(Vec::new());

/// Sets the bots that may use the screen now.
pub fn allow(bots: &[String]) {
    *ALLOWED.write().unwrap_or_else(std::sync::PoisonError::into_inner) = bots.to_vec();
}

/// How this app's words begin when macOS does not let it take a step yet (`mac_denied`).
pub const NOT_YET: &str = "OpenRustBot may not ";

pub fn allowed(bot: &str) -> bool {
    ALLOWED.read().unwrap_or_else(std::sync::PoisonError::into_inner).iter().any(|b| b == bot)
}

/// When a bot last pressed a key or moved the pointer here: the system counts that as use of the computer, which a
/// person who left it is not doing.
static PRESSED: RwLock<Option<std::time::Instant>> = RwLock::new(None);

/// How long ago a bot last did.
pub fn since_press() -> Option<std::time::Duration> {
    PRESSED.read().unwrap_or_else(std::sync::PoisonError::into_inner).map(|at| at.elapsed())
}

/// The screen after a step.
pub struct Shot {
    pub png: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

/// How long the screen is given to redraw after a step before its picture is taken.
#[cfg(target_os = "macos")]
const SETTLE: std::time::Duration = std::time::Duration::from_millis(500);

/// The scale from the display's points to the picture's pixels.
#[cfg(any(target_os = "macos", test))]
fn scale(points_w: f64, points_h: f64) -> f64 {
    (f64::from(protocol::computer::THIS_MAC_PICTURE_MAX) / points_w.max(points_h)).min(1.0)
}

/// Takes `bot`'s step and gives the screen afterwards; it stops part way when the bot may no longer use the screen.
pub fn take(bot: &str, step: &MacStep) -> Result<Shot, String> {
    if !allowed(bot) {
        return Err(STOPPED.into());
    }
    imp::take(&|| allowed(bot), step)
}

const STOPPED: &str = "The person took the screen back from you. Do not use it again unless they ask.";

#[cfg(target_os = "macos")]
mod imp {
    use super::{SETTLE, STOPPED, Shot, scale};
    use crate::screen_native::{self as native, Frame};
    use protocol::computer::{MacButton, MacStep};
    use std::ffi::c_void;

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct CGPoint {
        x: f64,
        y: f64,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct CGSize {
        width: f64,
        height: f64,
    }

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct CGRect {
        origin: CGPoint,
        size: CGSize,
    }

    type Event = *mut c_void;

    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGMainDisplayID() -> u32;
        fn CGDisplayBounds(display: u32) -> CGRect;
        fn CGEventCreateMouseEvent(source: *const c_void, kind: u32, at: CGPoint, button: u32) -> Event;
        fn CGEventCreateKeyboardEvent(source: *const c_void, key: u16, down: bool) -> Event;
        fn CGEventCreateScrollWheelEvent2(source: *const c_void, units: u32, count: u32, wheel1: i32, wheel2: i32, wheel3: i32) -> Event;
        fn CGEventKeyboardSetUnicodeString(event: Event, length: usize, text: *const u16);
        fn CGEventSetFlags(event: Event, flags: u64);
        fn CGEventSetIntegerValueField(event: Event, field: u32, value: i64);
        fn CGEventPost(tap: u32, event: Event);
    }

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFRelease(cf: *const c_void);
    }

    const HID_TAP: u32 = 0;
    const MOUSE_MOVED: u32 = 5;
    const CLICK_STATE: u32 = 1;
    const SCROLL_BY_LINE: u32 = 1;
    /// Down, up and dragged, per button.
    const LEFT: (u32, u32, u32, u32) = (1, 2, 6, 0);
    const RIGHT: (u32, u32, u32, u32) = (3, 4, 7, 1);
    const MIDDLE: (u32, u32, u32, u32) = (25, 26, 27, 2);

    /// Whether the bot may still use the screen, asked before each whole press, never between a press and its
    /// release, so stopping leaves no button or key held.
    type Go<'a> = &'a dyn Fn() -> bool;

    fn going(go: Go) -> Result<(), String> {
        if go() { Ok(()) } else { Err(STOPPED.into()) }
    }

    /// Posts the event made, with the keys held, and lets it go.
    fn post(event: Event, flags: u64) -> Result<(), String> {
        if event.is_null() {
            return Err("The system did not make the event.".into());
        }
        // SAFETY: `event` is a new CGEvent owned here, released once posted.
        unsafe {
            if flags != 0 {
                CGEventSetFlags(event, flags);
            }
            CGEventPost(HID_TAP, event);
            CFRelease(event);
        }
        *super::PRESSED.write().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(std::time::Instant::now());
        std::thread::sleep(std::time::Duration::from_millis(12));
        Ok(())
    }

    fn mouse(kind: u32, at: CGPoint, button: u32, clicks: i64, flags: u64) -> Result<(), String> {
        // SAFETY: a null source makes an event of the system's; the arguments are plain values.
        let event = unsafe { CGEventCreateMouseEvent(std::ptr::null(), kind, at, button) };
        if clicks > 0 && !event.is_null() {
            // SAFETY: `event` is the event just made.
            unsafe { CGEventSetIntegerValueField(event, CLICK_STATE, clicks) };
        }
        post(event, flags)
    }

    fn key(go: Go, code: u16, flags: u64) -> Result<(), String> {
        going(go)?;
        for down in [true, false] {
            // SAFETY: a null source makes an event of the system's.
            post(unsafe { CGEventCreateKeyboardEvent(std::ptr::null(), code, down) }, flags)?;
        }
        Ok(())
    }

    const RETURN: u16 = 36;
    const TAB: u16 = 48;

    /// Types the text a few characters to an event, never parting a character's halves, with a line break and a tab
    /// pressed as their keys, which apps take as the person's.
    fn type_text(go: Go, text: &str) -> Result<(), String> {
        let mut run = String::new();
        for c in text.chars().chain(std::iter::once('\0')) {
            if matches!(c, '\n' | '\t' | '\0') || run.chars().count() == 8 {
                type_run(go, &run)?;
                run.clear();
            }
            match c {
                '\n' => key(go, RETURN, 0)?,
                '\t' => key(go, TAB, 0)?,
                '\0' | '\r' => {}
                c => run.push(c),
            }
        }
        Ok(())
    }

    fn type_run(go: Go, run: &str) -> Result<(), String> {
        if run.is_empty() {
            return Ok(());
        }
        going(go)?;
        let chunk: Vec<u16> = run.encode_utf16().collect();
        for down in [true, false] {
            // SAFETY: a null source makes an event of the system's.
            let event = unsafe { CGEventCreateKeyboardEvent(std::ptr::null(), 0, down) };
            if !event.is_null() {
                // SAFETY: `event` is the event just made; `chunk` outlives the call.
                unsafe { CGEventKeyboardSetUnicodeString(event, chunk.len(), chunk.as_ptr()) };
            }
            post(event, 0)?;
        }
        Ok(())
    }

    fn display() -> CGRect {
        // SAFETY: no arguments; the main display always has bounds.
        unsafe { CGDisplayBounds(CGMainDisplayID()) }
    }

    /// The global point under the picture's pixel `(x, y)`.
    fn point(x: u32, y: u32) -> CGPoint {
        let d = display();
        let s = scale(d.size.width, d.size.height);
        let px = (f64::from(x) / s).clamp(0.0, d.size.width - 1.0);
        let py = (f64::from(y) / s).clamp(0.0, d.size.height - 1.0);
        CGPoint { x: d.origin.x + px, y: d.origin.y + py }
    }

    fn flags(modifiers: &[String]) -> u64 {
        modifiers
            .iter()
            .map(|m| match m.as_str() {
                "shift" => 0x0002_0000,
                "ctrl" => 0x0004_0000,
                "alt" => 0x0008_0000,
                "cmd" => 0x0010_0000,
                _ => 0,
            })
            .fold(0, |a, b| a | b)
    }

    /// A key's code on the US layout, as the system names keys whatever the layout.
    fn code(name: &str) -> Option<u16> {
        const LETTERS: [(char, u16); 36] = [
            ('a', 0), ('s', 1), ('d', 2), ('f', 3), ('h', 4), ('g', 5), ('z', 6), ('x', 7), ('c', 8), ('v', 9), ('b', 11), ('q', 12),
            ('w', 13), ('e', 14), ('r', 15), ('y', 16), ('t', 17), ('1', 18), ('2', 19), ('3', 20), ('4', 21), ('6', 22), ('5', 23),
            ('9', 25), ('7', 26), ('8', 28), ('0', 29), ('o', 31), ('u', 32), ('i', 34), ('p', 35), ('l', 37), ('j', 38), ('k', 40),
            ('n', 45), ('m', 46),
        ];
        const NAMED: [(&str, u16); 31] = [
            ("return", 36), ("enter", 36), ("tab", 48), ("space", 49), ("delete", 51), ("backspace", 51), ("escape", 53), ("esc", 53),
            ("forwarddelete", 117), ("home", 115), ("end", 119), ("pageup", 116), ("pagedown", 121), ("left", 123), ("right", 124),
            ("down", 125), ("up", 126), ("f1", 122), ("f2", 120), ("f3", 99), ("f4", 118), ("f5", 96), ("f6", 97), ("f7", 98),
            ("f8", 100), ("f9", 101), ("f10", 109), ("f11", 103), ("f12", 111), ("minus", 27), ("equal", 24),
        ];
        let mut chars = name.chars();
        if let (Some(c), None) = (chars.next(), chars.next()) {
            return LETTERS.iter().find(|(l, _)| *l == c).map(|(_, k)| *k);
        }
        NAMED.iter().find(|(n, _)| *n == name).map(|(_, k)| *k)
    }

    fn act(go: Go, step: &MacStep) -> Result<(), String> {
        match step {
            MacStep::Look => Ok(()),
            MacStep::Click { x, y, button, count, modifiers } => {
                let at = point(*x, *y);
                let (down, up, _, number) = match button {
                    MacButton::Left => LEFT,
                    MacButton::Right => RIGHT,
                    MacButton::Middle => MIDDLE,
                };
                let held = flags(modifiers);
                going(go)?;
                mouse(MOUSE_MOVED, at, 0, 0, 0)?;
                for click in 1..=i64::from((*count).clamp(1, 3)) {
                    going(go)?;
                    mouse(down, at, number, click, held)?;
                    mouse(up, at, number, click, held)?;
                }
                Ok(())
            }
            MacStep::Type { text } => type_text(go, text),
            MacStep::Key { key: name, modifiers } => {
                let code = code(name).ok_or_else(|| format!("{name:?} is not a key this app knows; use the names the tool lists."))?;
                key(go, code, flags(modifiers))
            }
            MacStep::Scroll { x, y, down, right } => {
                going(go)?;
                mouse(MOUSE_MOVED, point(*x, *y), 0, 0, 0)?;
                // SAFETY: a null source makes an event of the system's; up and left are positive to the system.
                post(unsafe { CGEventCreateScrollWheelEvent2(std::ptr::null(), SCROLL_BY_LINE, 2, -*down, -*right, 0) }, 0)
            }
            MacStep::Drag { from_x, from_y, to_x, to_y } => {
                let (from, to) = (point(*from_x, *from_y), point(*to_x, *to_y));
                let (down, up, dragged, number) = LEFT;
                going(go)?;
                mouse(MOUSE_MOVED, from, 0, 0, 0)?;
                mouse(down, from, number, 1, 0)?;
                let mut at = from;
                for i in 1..=12 {
                    if !go() {
                        mouse(up, at, number, 1, 0)?;
                        return Err(STOPPED.into());
                    }
                    let f = f64::from(i) / 12.0;
                    at = CGPoint { x: from.x + (to.x - from.x) * f, y: from.y + (to.y - from.y) * f };
                    mouse(dragged, at, number, 0, 0)?;
                }
                mouse(up, to, number, 1, 0)
            }
        }
    }

    pub fn take(go: Go, step: &MacStep) -> Result<Shot, String> {
        if !native::may_capture() {
            native::ask_to_capture();
            return Err("OpenRustBot may not see the screen yet: the person has to allow it in System Settings › Privacy & \
                        Security › Screen Recording. Tell them so and wait."
                .into());
        }
        if !matches!(step, MacStep::Look) {
            if !native::may_read(true) {
                return Err("OpenRustBot may not use the mouse and keyboard yet: the person has to allow it in System \
                            Settings › Privacy & Security › Accessibility. Tell them so and wait."
                    .into());
            }
            act(go, step)?;
            std::thread::sleep(SETTLE);
        }
        picture()
    }

    fn picture() -> Result<Shot, String> {
        let d = display();
        let frame = Frame { x: d.origin.x, y: d.origin.y, w: d.size.width, h: d.size.height };
        let png = native::capture(frame)?;
        let full = image::load_from_memory_with_format(&png, image::ImageFormat::Png).map_err(|e| e.to_string())?;
        let s = scale(d.size.width, d.size.height);
        let (width, height) = ((d.size.width * s).round().max(1.0) as u32, (d.size.height * s).round().max(1.0) as u32);
        let small = full.resize_exact(width, height, image::imageops::FilterType::Triangle);
        let mut out = std::io::Cursor::new(Vec::new());
        small.write_to(&mut out, image::ImageFormat::Png).map_err(|e| e.to_string())?;
        Ok(Shot { png: out.into_inner(), width, height })
    }
}

#[cfg(not(target_os = "macos"))]
mod imp {
    use super::Shot;
    use protocol::computer::MacStep;

    pub fn take(_: &dyn Fn() -> bool, _: &MacStep) -> Result<Shot, String> {
        Err("Only a Mac's screen can be used this way.".into())
    }
}

#[cfg(test)]
mod tests {
    use super::{STOPPED, allow, scale, take};
    use protocol::computer::MacStep;

    #[test]
    fn a_bot_not_allowed_now_takes_no_step() {
        allow(&["chosen".to_owned()]);
        assert_eq!(take("another", &MacStep::Look).err().as_deref(), Some(STOPPED));
        allow(&[]);
        assert_eq!(take("chosen", &MacStep::Type { text: "hi".into() }).err().as_deref(), Some(STOPPED), "a bot no longer chosen");
    }

    #[test]
    fn a_large_display_is_made_smaller_and_a_small_one_is_kept() {
        assert!((scale(2880.0, 1800.0) - 0.5).abs() < 1e-9);
        assert!((scale(1440.0, 900.0) - 1.0).abs() < 1e-9);
        assert!((scale(1280.0, 800.0) - 1.0).abs() < 1e-9, "never made larger");
    }
}
