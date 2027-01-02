//! What asking about the screen needs from the computer: where the pointer is, a picture of a display, which other
//! app's window lies under a point, and the element of that window there with the words it shows.
//!
//! Each comes from the system's own interfaces, through the C functions of Core Foundation, Core Graphics and the
//! accessibility API, declared here as the system's headers give them. The picture is taken by the system's
//! `screencapture` tool, which writes a PNG at the display's own resolution and works on every macOS the app runs on.
//!
//! The picture needs the Screen Recording permission and the element the Accessibility one; without them the picture
//! is missing or shows only the desktop, and the element is the whole window. Elsewhere than on a Mac there is none of
//! this yet: every function answers that nothing is known.

/// A rectangle in global screen points, from the top-left of the main display.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Frame {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

impl Frame {
    pub fn contains(&self, x: f64, y: f64) -> bool {
        x >= self.x && y >= self.y && x < self.x + self.w && y < self.y + self.h
    }

    /// Whether some of the two is in the same place; sharing an edge is not.
    pub fn overlaps(&self, other: &Frame) -> bool {
        self.x < other.x + other.w && other.x < self.x + self.w && self.y < other.y + other.h && other.y < self.y + self.h
    }
}

/// Another app's window on screen.
#[derive(Clone, Debug, PartialEq)]
pub struct Window {
    pub pid: i32,
    pub frame: Frame,
    /// The app's name, as the system lists it.
    pub app: String,
    /// One of this app's own windows: framed whole, as its elements would be asked of the app the layer is in.
    pub own: bool,
}

/// The longest text read out of an element.
pub const TEXT_MAX: usize = 6000;

#[cfg(target_os = "macos")]
pub use mac::*;

#[cfg(not(target_os = "macos"))]
pub use other::*;

#[cfg(not(target_os = "macos"))]
mod other {
    use super::{Frame, Window};

    pub struct Element;

    pub fn pointer() -> Option<(f64, f64)> {
        None
    }
    pub fn may_capture() -> bool {
        false
    }
    pub fn ask_to_capture() {}
    pub fn capture(_: Frame) -> Result<Vec<u8>, String> {
        Err("unsupported".into())
    }
    pub fn windows() -> Vec<Window> {
        Vec::new()
    }
    pub fn may_read(_: bool) -> bool {
        false
    }
    pub fn open_up(_: i32) {}
    pub fn element_at(_: i32, _: f64, _: f64) -> Option<Element> {
        None
    }
    impl Element {
        pub fn frame(&self) -> Option<Frame> {
            None
        }
        pub fn parent(&self) -> Option<Element> {
            None
        }
        pub fn is_window(&self) -> bool {
            true
        }
        pub fn role(&self) -> Option<String> {
            None
        }
        pub fn text(&self) -> String {
            String::new()
        }
    }
}

#[cfg(target_os = "macos")]
mod mac {
    use super::{Frame, TEXT_MAX, Window};
    use std::ffi::c_void;

    type Ref = *const c_void;

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct Point {
        x: f64,
        y: f64,
    }

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct Size {
        w: f64,
        h: f64,
    }

    #[repr(C)]
    #[derive(Clone, Copy, Default)]
    struct Rect {
        origin: Point,
        size: Size,
    }

    const UTF8: u32 = 0x0800_0100;
    const SINT32: isize = 3;
    const ON_SCREEN_ONLY: u32 = 1 << 0;
    const EXCLUDE_DESKTOP: u32 = 1 << 4;
    const AX_POINT: u32 = 1;
    const AX_SIZE: u32 = 2;
    /// How long one question to another app may take, in seconds: an app that does not answer must not hold up the
    /// layer the person moves over.
    const AX_WAIT: f32 = 0.15;
    /// The most elements read for the words under one element, and how deep.
    const NODES_MAX: usize = 400;
    const DEPTH_MAX: usize = 40;

    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        static kCFTypeDictionaryKeyCallBacks: c_void;
        static kCFTypeDictionaryValueCallBacks: c_void;
        static kCFBooleanTrue: Ref;
        fn CFRelease(cf: Ref);
        fn CFRetain(cf: Ref) -> Ref;
        fn CFGetTypeID(cf: Ref) -> usize;
        fn CFStringGetTypeID() -> usize;
        fn CFArrayGetTypeID() -> usize;
        fn CFStringCreateWithBytes(alloc: Ref, bytes: *const u8, len: isize, encoding: u32, external: u8) -> Ref;
        fn CFStringGetLength(s: Ref) -> isize;
        fn CFStringGetMaximumSizeForEncoding(len: isize, encoding: u32) -> isize;
        fn CFStringGetCString(s: Ref, buf: *mut i8, size: isize, encoding: u32) -> u8;
        fn CFArrayGetCount(a: Ref) -> isize;
        fn CFArrayGetValueAtIndex(a: Ref, i: isize) -> Ref;
        fn CFDictionaryGetValue(d: Ref, key: Ref) -> Ref;
        fn CFDictionaryCreate(alloc: Ref, keys: *const Ref, values: *const Ref, n: isize, kc: *const c_void, vc: *const c_void) -> Ref;
        fn CFNumberGetValue(n: Ref, kind: isize, out: *mut c_void) -> u8;
    }

    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        static kCGWindowOwnerPID: Ref;
        static kCGWindowOwnerName: Ref;
        static kCGWindowLayer: Ref;
        static kCGWindowBounds: Ref;
        fn CGEventCreate(source: Ref) -> Ref;
        fn CGEventGetLocation(event: Ref) -> Point;
        fn CGWindowListCopyWindowInfo(option: u32, relative_to: u32) -> Ref;
        fn CGRectMakeWithDictionaryRepresentation(dict: Ref, rect: *mut Rect) -> bool;
        fn CGPreflightScreenCaptureAccess() -> bool;
        fn CGRequestScreenCaptureAccess() -> bool;
    }

    #[link(name = "ApplicationServices", kind = "framework")]
    unsafe extern "C" {
        static kAXTrustedCheckOptionPrompt: Ref;
        fn AXIsProcessTrusted() -> u8;
        fn AXIsProcessTrustedWithOptions(options: Ref) -> u8;
        fn AXUIElementCreateApplication(pid: i32) -> Ref;
        fn AXUIElementCopyElementAtPosition(app: Ref, x: f32, y: f32, out: *mut Ref) -> i32;
        fn AXUIElementCopyAttributeValue(el: Ref, attribute: Ref, out: *mut Ref) -> i32;
        fn AXUIElementSetMessagingTimeout(el: Ref, seconds: f32) -> i32;
        fn AXUIElementSetAttributeValue(el: Ref, attribute: Ref, value: Ref) -> i32;
        fn AXValueGetTypeID() -> usize;
        fn AXValueGetValue(value: Ref, kind: u32, out: *mut c_void) -> u8;
    }

    /// A Core Foundation object this side owns, released when dropped.
    struct Owned(Ref);

    impl Owned {
        fn new(r: Ref) -> Option<Owned> {
            (!r.is_null()).then_some(Owned(r))
        }
    }

    impl Drop for Owned {
        fn drop(&mut self) {
            // SAFETY: made non-null by `new`, from a Create or Copy call whose object this side owns.
            unsafe { CFRelease(self.0) }
        }
    }

    fn cf_string(s: &str) -> Owned {
        // SAFETY: the bytes are valid UTF-8 for their length; the string is owned and released by `Owned`.
        let r = unsafe { CFStringCreateWithBytes(std::ptr::null(), s.as_ptr(), s.len() as isize, UTF8, 0) };
        Owned(r)
    }

    /// The words of a CFString; none for anything else.
    fn rust_string(r: Ref) -> Option<String> {
        if r.is_null() {
            return None;
        }
        // SAFETY: `r` is a live CF object; its type is checked before it is read as a string.
        unsafe {
            if CFGetTypeID(r) != CFStringGetTypeID() {
                return None;
            }
            let size = CFStringGetMaximumSizeForEncoding(CFStringGetLength(r), UTF8) + 1;
            let mut buf = vec![0_u8; usize::try_from(size).ok()?];
            if CFStringGetCString(r, buf.as_mut_ptr().cast(), size, UTF8) == 0 {
                return None;
            }
            let end = buf.iter().position(|b| *b == 0).unwrap_or(buf.len());
            buf.truncate(end);
            String::from_utf8(buf).ok()
        }
    }

    fn number(r: Ref) -> Option<i32> {
        if r.is_null() {
            return None;
        }
        let mut out = 0_i32;
        // SAFETY: `r` comes from a window's dictionary under a key whose value is a CFNumber; `out` fits a SInt32.
        let ok = unsafe { CFNumberGetValue(r, SINT32, (&raw mut out).cast()) };
        (ok != 0).then_some(out)
    }

    /// The pointer, in global points.
    pub fn pointer() -> Option<(f64, f64)> {
        // SAFETY: an event made only to read where the pointer is, released by `Owned`.
        let event = Owned::new(unsafe { CGEventCreate(std::ptr::null()) })?;
        let p = unsafe { CGEventGetLocation(event.0) };
        Some((p.x, p.y))
    }

    /// Whether the app may take pictures of the screen.
    pub fn may_capture() -> bool {
        // SAFETY: no arguments; it only reads the permission.
        unsafe { CGPreflightScreenCaptureAccess() }
    }

    /// Asks the person for the Screen Recording permission; the system shows its own request once, and after that
    /// only its settings change it.
    pub fn ask_to_capture() {
        // SAFETY: no arguments.
        unsafe {
            CGRequestScreenCaptureAccess();
        }
    }

    /// A PNG of `frame`, at the pixels of the display it is on.
    pub fn capture(frame: Frame) -> Result<Vec<u8>, String> {
        let path = std::env::temp_dir().join(format!("openrustbot-screen-{}-{}.png", std::process::id(), crate::now_ms()));
        let rect = format!("-R{},{},{},{}", frame.x.round(), frame.y.round(), frame.w.round(), frame.h.round());
        let status = std::process::Command::new("/usr/sbin/screencapture")
            .args(["-x", "-t", "png", &rect])
            .arg(&path)
            .status()
            .map_err(|e| e.to_string())?;
        let read = std::fs::read(&path);
        let _ = std::fs::remove_file(&path);
        if !status.success() {
            return Err(format!("screencapture: {status}"));
        }
        read.map_err(|e| e.to_string())
    }

    /// The apps' windows on screen, the frontmost first, this app's own marked. The menu bar, the Dock and other
    /// layers above ordinary windows, the layer the person picks on among them, are left out.
    pub fn windows() -> Vec<Window> {
        let me = std::process::id() as i32;
        // SAFETY: the list is owned and released by `Owned`; each entry and value is read with its documented type.
        let Some(list) = Owned::new(unsafe { CGWindowListCopyWindowInfo(ON_SCREEN_ONLY | EXCLUDE_DESKTOP, 0) }) else {
            return Vec::new();
        };
        let mut out = Vec::new();
        unsafe {
            if CFGetTypeID(list.0) != CFArrayGetTypeID() {
                return out;
            }
            for i in 0..CFArrayGetCount(list.0) {
                let d = CFArrayGetValueAtIndex(list.0, i);
                let (Some(pid), Some(layer)) = (number(CFDictionaryGetValue(d, kCGWindowOwnerPID)), number(CFDictionaryGetValue(d, kCGWindowLayer))) else {
                    continue;
                };
                if layer != 0 {
                    continue;
                }
                let bounds = CFDictionaryGetValue(d, kCGWindowBounds);
                let mut r = Rect::default();
                if bounds.is_null() || !CGRectMakeWithDictionaryRepresentation(bounds, &raw mut r) {
                    continue;
                }
                let frame = Frame { x: r.origin.x, y: r.origin.y, w: r.size.w, h: r.size.h };
                if frame.w < 2.0 || frame.h < 2.0 {
                    continue;
                }
                let app = rust_string(CFDictionaryGetValue(d, kCGWindowOwnerName)).unwrap_or_default();
                out.push(Window { pid, frame, app, own: pid == me });
            }
        }
        out
    }

    /// Whether the app may read other apps' elements; `ask` has the system ask the person when it may not.
    pub fn may_read(ask: bool) -> bool {
        // SAFETY: the options dictionary holds one CF key and value and is released by `Owned`.
        unsafe {
            if !ask {
                return AXIsProcessTrusted() != 0;
            }
            let keys = [kAXTrustedCheckOptionPrompt];
            let values = [kCFBooleanTrue];
            let options = Owned::new(CFDictionaryCreate(
                std::ptr::null(),
                keys.as_ptr(),
                values.as_ptr(),
                1,
                &raw const kCFTypeDictionaryKeyCallBacks,
                &raw const kCFTypeDictionaryValueCallBacks,
            ));
            AXIsProcessTrustedWithOptions(options.as_ref().map_or(std::ptr::null(), |o| o.0)) != 0
        }
    }

    /// Asks app `pid` to show its elements to the accessibility API. Apps built on Chromium (browsers, Slack, VS Code
    /// and other Electron apps) keep their pages' elements to themselves until asked, and the whole page is then one
    /// element; once asked they build them, which takes a moment. Other apps ignore it.
    pub fn open_up(pid: i32) {
        let key = cf_string("AXManualAccessibility");
        // SAFETY: the app element is owned and released by `Owned`; the value is the shared true constant.
        unsafe {
            let Some(app) = Owned::new(AXUIElementCreateApplication(pid)) else { return };
            AXUIElementSetMessagingTimeout(app.0, AX_WAIT);
            AXUIElementSetAttributeValue(app.0, key.0, kCFBooleanTrue);
        }
    }

    /// An element of another app's window.
    pub struct Element(Owned);

    /// The element of app `pid` at the global point, asked of that app alone so the layer the person moves over is
    /// never the answer.
    pub fn element_at(pid: i32, x: f64, y: f64) -> Option<Element> {
        // SAFETY: the app element and the one found are owned and released by `Owned`.
        unsafe {
            let app = Owned::new(AXUIElementCreateApplication(pid))?;
            AXUIElementSetMessagingTimeout(app.0, AX_WAIT);
            let mut found: Ref = std::ptr::null();
            if AXUIElementCopyElementAtPosition(app.0, x as f32, y as f32, &raw mut found) != 0 {
                return None;
            }
            let found = Owned::new(found)?;
            AXUIElementSetMessagingTimeout(found.0, AX_WAIT);
            Some(Element(found))
        }
    }

    impl Element {
        /// The value of the attribute `name`, owned.
        fn attribute(&self, name: &str) -> Option<Owned> {
            let key = cf_string(name);
            let mut out: Ref = std::ptr::null();
            // SAFETY: the element and key are live; a copied value is owned by the caller.
            let err = unsafe { AXUIElementCopyAttributeValue((self.0).0, key.0, &raw mut out) };
            if err != 0 {
                return None;
            }
            Owned::new(out)
        }

        fn words(&self, name: &str) -> Option<String> {
            let v = self.attribute(name)?;
            rust_string(v.0).map(|s| s.trim().to_owned()).filter(|s| !s.is_empty())
        }

        /// Where the element is on screen.
        pub fn frame(&self) -> Option<Frame> {
            let (at, size) = (self.attribute("AXPosition")?, self.attribute("AXSize")?);
            let mut p = Point::default();
            let mut s = Size::default();
            // SAFETY: both values are checked to be AXValues before they are read as a point and a size.
            unsafe {
                if CFGetTypeID(at.0) != AXValueGetTypeID() || CFGetTypeID(size.0) != AXValueGetTypeID() {
                    return None;
                }
                if AXValueGetValue(at.0, AX_POINT, (&raw mut p).cast()) == 0 || AXValueGetValue(size.0, AX_SIZE, (&raw mut s).cast()) == 0 {
                    return None;
                }
            }
            Some(Frame { x: p.x, y: p.y, w: s.w, h: s.h })
        }

        pub fn parent(&self) -> Option<Element> {
            let p = self.attribute("AXParent")?;
            // SAFETY: a parent is an element of the same app.
            unsafe { AXUIElementSetMessagingTimeout(p.0, AX_WAIT) };
            Some(Element(p))
        }

        pub fn role(&self) -> Option<String> {
            self.words("AXRole")
        }

        /// Whether the element is a whole window or the app itself, above which there is nothing to widen to.
        pub fn is_window(&self) -> bool {
            matches!(self.role().as_deref(), Some("AXWindow" | "AXApplication" | "AXSheet" | "AXDrawer"))
        }

        fn children(&self) -> Vec<Element> {
            let Some(list) = self.attribute("AXChildren") else { return Vec::new() };
            let mut out = Vec::new();
            // SAFETY: the list is checked to be an array; each child is retained before it is kept, as `Owned`
            // releases it.
            unsafe {
                if CFGetTypeID(list.0) != CFArrayGetTypeID() {
                    return out;
                }
                for i in 0..CFArrayGetCount(list.0) {
                    let child = CFArrayGetValueAtIndex(list.0, i);
                    if child.is_null() {
                        continue;
                    }
                    CFRetain(child);
                    AXUIElementSetMessagingTimeout(child, AX_WAIT);
                    out.push(Element(Owned(child)));
                }
            }
            out
        }

        /// The words the element and what is inside it show, in reading order, at most [`TEXT_MAX`] characters.
        /// What a password field holds is never read.
        pub fn text(&self) -> String {
            let mut read = Read { lines: Vec::new(), nodes: 0, size: 0 };
            self.gather(&mut read, 0);
            read.lines.join("\n").chars().take(TEXT_MAX).collect()
        }

        fn gather(&self, read: &mut Read, depth: usize) {
            if read.nodes >= NODES_MAX || read.size >= TEXT_MAX || depth > DEPTH_MAX {
                return;
            }
            read.nodes += 1;
            if self.role().as_deref() == Some("AXSecureTextField") {
                return;
            }
            for name in ["AXTitle", "AXValue", "AXDescription"] {
                if let Some(w) = self.words(name)
                    && read.lines.last() != Some(&w)
                {
                    read.size += w.chars().count() + 1;
                    read.lines.push(w);
                }
            }
            for child in self.children() {
                child.gather(read, depth + 1);
            }
        }
    }

    /// The words read so far out of an element and what is inside it.
    struct Read {
        lines: Vec<String>,
        nodes: usize,
        size: usize,
    }
}
