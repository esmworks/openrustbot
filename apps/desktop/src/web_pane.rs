//! A bot's page shown inside the window. The app draws its own interface, so the page is the system's web view laid
//! over the place the interface keeps for it: macOS's WKWebView, the engine Safari runs, placed by the rect that place
//! reports and hidden whenever the interface shows something else there. The view stays on the server's own address:
//! a link to anywhere else opens in the person's browser, as does a page asking for a new window. A file a bot sent is
//! shown in the same view, kept to that file, or, for a document only the system's Quick Look can draw, in a Quick
//! Look view laid over the same place.
//!
//! Elsewhere, and in a headless run, there is no view and pages open in the browser.

/// Whether a page can be shown inside the window now.
pub fn available() -> bool {
    imp::available()
}

/// Loads `url` into the view, which takes navigation only within `origin` (`scheme://host[:port]`). Shown once placed.
pub fn load(url: &str, origin: &str) -> bool {
    imp::load(url, origin)
}

/// Shows a file of this computer's in the view: it reads that file's folder and nothing else, and goes nowhere from it.
pub fn load_file(path: &std::path::Path) -> bool {
    imp::load_file(path)
}

/// Shows a document of this computer's (a Word, Excel or PowerPoint file, and the others the system can show) as
/// macOS's Quick Look draws it, in the view's place. False where it cannot.
pub fn load_look(path: &std::path::Path) -> bool {
    imp::load_look(path)
}

/// Shows a page made here, such as a file's words; it reads nothing and goes nowhere.
pub fn load_html(html: &str) -> bool {
    imp::load_html(html)
}

/// Puts the view over `rect` (`[x, y, w, h]` in the view's points, from the window's top left) at UI zoom `zoom`.
pub fn place(rect: [f32; 4], zoom: f32) {
    imp::place(rect, zoom);
}

/// Shows or hides the view; hidden, it keeps its page, so coming back shows it as it was.
pub fn set_shown(shown: bool) {
    imp::set_shown(shown);
}

/// Loads the page again.
pub fn reload() {
    imp::reload();
}

/// Drops the view and its page.
pub fn close() {
    imp::close();
}

#[cfg(any(target_os = "macos", test))]
/// What the view does with a navigation to `url`.
#[derive(Debug, PartialEq, Eq)]
enum Step {
    Allow,
    /// Opened in the person's browser instead.
    Outside,
    Cancel,
}

#[cfg(any(target_os = "macos", test))]
/// The view stays on `origin`: a server's address, a file's folder (`file:///…/`), or nothing for a page made here.
/// A page made here may be a file someone sent, which could step off to a page without its rule or open the browser
/// unasked (a `meta` refresh), so it goes nowhere after its first load, and out only on a link pressed (`link`).
fn step(url: &str, origin: &str, main_frame: bool, link: bool) -> Step {
    if origin.is_empty() {
        return match () {
            _ if url.starts_with("about:") => Step::Allow,
            _ if main_frame && link => Step::Outside,
            _ => Step::Cancel,
        };
    }
    let ours = origin_of(url).is_some_and(|o| o == origin) || (url.starts_with("file:") && origin.starts_with("file:") && url.starts_with(origin));
    if ours || url.starts_with("about:") || url.starts_with("blob:") || url.starts_with("data:") {
        Step::Allow
    } else if main_frame {
        Step::Outside
    } else {
        Step::Cancel
    }
}

/// The `scheme://host[:port]` of an address, lower-cased; None for one without them.
pub fn origin_of(url: &str) -> Option<String> {
    let (scheme, rest) = url.split_once("://")?;
    let host = rest.split(['/', '?', '#']).next()?;
    let host = host.rsplit('@').next()?;
    (!scheme.is_empty() && !host.is_empty()).then(|| format!("{}://{}", scheme.to_ascii_lowercase(), host.to_ascii_lowercase()))
}

#[cfg(target_os = "macos")]
mod imp {
    use objc2::rc::Retained;
    use objc2::runtime::{Bool, NSObject, NSObjectProtocol, ProtocolObject};
    use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
    use objc2_app_kit::{NSAlert, NSAlertFirstButtonReturn, NSApplication, NSView};
    use objc2_foundation::{NSError, NSPoint, NSRect, NSSize, NSString, NSURL, NSURLRequest};
    use objc2_web_kit::{
        WKFrameInfo, WKNavigation, WKNavigationAction, WKNavigationActionPolicy, WKNavigationType, WKNavigationDelegate, WKUIDelegate, WKWebView,
        WKWebViewConfiguration, WKWindowFeatures,
    };
    use std::cell::RefCell;

    pub struct Ivars {
        origin: RefCell<String>,
    }

    define_class!(
        #[unsafe(super(NSObject))]
        #[thread_kind = MainThreadOnly]
        #[name = "OpenRustBotPageDelegate"]
        #[ivars = Ivars]
        struct Delegate;

        unsafe impl NSObjectProtocol for Delegate {}

        unsafe impl WKNavigationDelegate for Delegate {
            #[unsafe(method(webView:decidePolicyForNavigationAction:decisionHandler:))]
            fn decide(&self, _web: &WKWebView, action: &WKNavigationAction, handler: &block2::DynBlock<dyn Fn(WKNavigationActionPolicy)>) {
                let url = address(action);
                let main_frame = unsafe { action.targetFrame() }.is_none_or(|f| unsafe { f.isMainFrame() });
                let link = unsafe { action.navigationType() } == WKNavigationType::LinkActivated;
                let step = super::step(&url, &self.ivars().origin.borrow(), main_frame, link);
                if step == super::Step::Outside {
                    open_outside(&url);
                }
                let policy = if step == super::Step::Allow { WKNavigationActionPolicy::Allow } else { WKNavigationActionPolicy::Cancel };
                handler.call((policy,));
            }

            // A page that does not come (the server away, no network) would leave the place empty; it says why.
            #[unsafe(method(webView:didFailProvisionalNavigation:withError:))]
            fn failed(&self, web: &WKWebView, _navigation: Option<&WKNavigation>, error: &NSError) {
                // Cancelled: a newer load took its place, or the view stopped one it turned away.
                let stopped = error.code() == -999 || (error.domain().to_string() == "WebKitErrorDomain" && error.code() == 102);
                if stopped {
                    return;
                }
                let words = crate::text::t!("apps_page_failed", error = error.localizedDescription());
                let html = format!(
                    "<!doctype html><meta charset=utf-8><meta name=color-scheme content=\"light dark\"><body style=\"margin:0;height:100vh;display:grid;place-items:center;font:15px -apple-system,sans-serif;color:GrayText\">{}</body>",
                    escape(&words)
                );
                unsafe { web.loadHTMLString_baseURL(&NSString::from_str(&html), None) };
            }
        }

        unsafe impl WKUIDelegate for Delegate {
            #[unsafe(method_id(webView:createWebViewWithConfiguration:forNavigationAction:windowFeatures:))]
            fn new_window(
                &self,
                _web: &WKWebView,
                _config: &WKWebViewConfiguration,
                action: &WKNavigationAction,
                _features: &WKWindowFeatures,
            ) -> Option<Retained<WKWebView>> {
                open_outside(&address(action));
                None
            }

            // Without these the view answers a page's alert and confirm itself, unseen: nothing, and no.
            #[unsafe(method(webView:runJavaScriptAlertPanelWithMessage:initiatedByFrame:completionHandler:))]
            fn alert(&self, _web: &WKWebView, message: &NSString, _frame: &WKFrameInfo, handler: &block2::DynBlock<dyn Fn()>) {
                ask(message, false);
                handler.call(());
            }

            #[unsafe(method(webView:runJavaScriptConfirmPanelWithMessage:initiatedByFrame:completionHandler:))]
            fn confirm(&self, _web: &WKWebView, message: &NSString, _frame: &WKFrameInfo, handler: &block2::DynBlock<dyn Fn(Bool)>) {
                let yes = ask(message, true);
                handler.call((Bool::new(yes),));
            }
        }
    );

    /// Shows a page's message over the window and waits for the person; true when they chose OK.
    fn ask(message: &NSString, cancel: bool) -> bool {
        let Some(mtm) = MainThreadMarker::new() else { return false };
        let alert = NSAlert::new(mtm);
        alert.setMessageText(message);
        alert.addButtonWithTitle(&NSString::from_str(crate::text::t!("apps_page_ok")));
        if cancel {
            alert.addButtonWithTitle(&NSString::from_str(crate::text::t!("apps_page_cancel")));
        }
        alert.runModal() == NSAlertFirstButtonReturn
    }

    fn escape(words: &str) -> String {
        words.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;")
    }

    fn address(action: &WKNavigationAction) -> String {
        unsafe { action.request().URL() }.and_then(|u| u.absoluteString()).map(|s| s.to_string()).unwrap_or_default()
    }

    fn open_outside(url: &str) {
        if url.starts_with("https://") || url.starts_with("http://") || url.starts_with("mailto:") {
            let _ = crate::system_open::open(url);
        }
    }

    // Quick Look's view is in the Quartz framework.
    #[link(name = "Quartz", kind = "framework")]
    unsafe extern "C" {}

    struct Pane {
        view: Retained<WKWebView>,
        delegate: Retained<Delegate>,
        /// Quick Look's view, while a document is shown in it in the web view's place.
        look: Option<Retained<NSView>>,
        /// Window points, from the top left.
        rect: Option<[f64; 4]>,
        shown: bool,
    }

    thread_local! {
        static PANE: RefCell<Option<Pane>> = const { RefCell::new(None) };
    }

    fn content_view(mtm: MainThreadMarker) -> Option<Retained<NSView>> {
        let app = NSApplication::sharedApplication(mtm);
        let window = app.mainWindow().or_else(|| app.keyWindow()).or_else(|| app.windows().firstObject())?;
        window.contentView()
    }

    pub fn available() -> bool {
        !rune::is_headless() && MainThreadMarker::new().and_then(content_view).is_some()
    }

    pub fn load(url: &str, origin: &str) -> bool {
        let Some(nsurl) = NSURL::URLWithString(&NSString::from_str(url)) else { return false };
        with_pane(origin, |view| unsafe {
            view.loadRequest(&NSURLRequest::requestWithURL(&nsurl));
        })
    }

    pub fn load_file(path: &std::path::Path) -> bool {
        // Links resolved (`/var` is `/private/var`), so the addresses the view reports start as the folder's does.
        let Ok(path) = std::fs::canonicalize(path) else { return false };
        let (Some(file), Some(folder)) = (path.to_str(), path.parent().and_then(|f| f.to_str())) else { return false };
        let url = NSURL::fileURLWithPath(&NSString::from_str(file));
        let folder = NSURL::fileURLWithPath_isDirectory(&NSString::from_str(folder), true);
        let origin = folder.absoluteString().map(|s| s.to_string()).unwrap_or_default();
        if !origin.ends_with('/') {
            return false;
        }
        with_pane(&origin, |view| unsafe {
            view.loadFileURL_allowingReadAccessToURL(&url, &folder);
        })
    }

    pub fn load_html(html: &str) -> bool {
        with_pane("", |view| unsafe {
            view.loadHTMLString_baseURL(&NSString::from_str(html), None);
        })
    }

    /// The view, made on first use, told which origin it stays on, then given what to load.
    fn with_pane(origin: &str, load: impl FnOnce(&WKWebView)) -> bool {
        on_pane(|pane| {
            drop_look(pane);
            *pane.delegate.ivars().origin.borrow_mut() = origin.to_owned();
            load(&pane.view);
        })
    }

    pub fn load_look(path: &std::path::Path) -> bool {
        let Ok(path) = std::fs::canonicalize(path) else { return false };
        let Some(file) = path.to_str() else { return false };
        let Some(class) = objc2::runtime::AnyClass::get(c"QLPreviewView") else { return false };
        let url = NSURL::fileURLWithPath(&NSString::from_str(file));
        on_pane(|pane| {
            let look = match pane.look.take() {
                Some(look) => Some(look),
                None => {
                    let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(0.0, 0.0));
                    // QLPreviewViewStyleNormal: the document with the controls its kind has.
                    let made: Option<Retained<NSView>> = unsafe {
                        let blank: objc2::rc::Allocated<NSView> = msg_send![class, alloc];
                        msg_send![blank, initWithFrame: frame, style: 0usize]
                    };
                    if let (Some(look), Some(sup)) = (&made, unsafe { pane.view.superview() }) {
                        sup.addSubview(look);
                    }
                    made
                }
            };
            if let Some(look) = &look {
                let _: () = unsafe { msg_send![&**look, setPreviewItem: &*url] };
            }
            pane.look = look;
        }) && PANE.with_borrow(|slot| slot.as_ref().is_some_and(|p| p.look.is_some()))
    }

    /// Ends Quick Look's view, which lets the document go.
    fn drop_look(pane: &mut Pane) {
        if let Some(look) = pane.look.take() {
            give_keys_back(&look);
            let _: () = unsafe { msg_send![&*look, close] };
            look.removeFromSuperview();
        }
    }

    /// The pane, made with its web view on first use, given `change`, then laid where the last page stood until its
    /// place reports otherwise.
    fn on_pane(change: impl FnOnce(&mut Pane)) -> bool {
        let Some(mtm) = MainThreadMarker::new() else { return false };
        let Some(content) = content_view(mtm) else { return false };
        PANE.with_borrow_mut(|slot| {
            if slot.is_none() {
                let config = unsafe { WKWebViewConfiguration::new(mtm) };
                let frame = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(0.0, 0.0));
                let view = unsafe { WKWebView::initWithFrame_configuration(WKWebView::alloc(mtm), frame, &config) };
                let delegate: Retained<Delegate> = {
                    let this = Delegate::alloc(mtm).set_ivars(Ivars { origin: RefCell::new(String::new()) });
                    unsafe { msg_send![super(this), init] }
                };
                unsafe {
                    view.setNavigationDelegate(Some(ProtocolObject::from_ref(&*delegate)));
                    view.setUIDelegate(Some(ProtocolObject::from_ref(&*delegate)));
                }
                view.setHidden(true);
                content.addSubview(&view);
                *slot = Some(Pane { view, delegate, look: None, rect: None, shown: false });
            }
            let Some(pane) = slot.as_mut() else { return };
            change(pane);
            apply(pane);
        });
        true
    }

    fn apply(pane: &Pane) {
        let web: &NSView = &pane.view;
        let views = [Some(web), pane.look.as_deref()];
        let Some([x, y, w, h]) = pane.rect else {
            views.into_iter().flatten().for_each(|v| v.setHidden(true));
            return;
        };
        if let Some(sup) = unsafe { pane.view.superview() } {
            let height = sup.bounds().size.height;
            // AppKit counts up from the bottom unless the view says it is flipped.
            let top = if sup.isFlipped() { y } else { height - y - h };
            let frame = NSRect::new(NSPoint::new(x, top), NSSize::new(w.max(0.0), h.max(0.0)));
            views.into_iter().flatten().for_each(|v| v.setFrame(frame));
        }
        // Quick Look's view, while there is one, stands in the web view's place.
        pane.view.setHidden(!pane.shown || pane.look.is_some());
        if let Some(look) = &pane.look {
            look.setHidden(!pane.shown);
        }
        if !pane.shown {
            views.into_iter().flatten().for_each(give_keys_back);
        } else if pane.look.is_some() {
            give_keys_back(&pane.view);
        }
    }

    /// A hidden or removed view keeps the keys it took when clicked; the app's own view takes them back.
    fn give_keys_back(view: &NSView) {
        let Some(window) = view.window() else { return };
        let Some(first) = window.firstResponder() else { return };
        if first.downcast_ref::<NSView>().is_some_and(|v| v.isDescendantOf(view)) {
            let content = window.contentView();
            window.makeFirstResponder(content.as_deref().map(|v| &**v));
        }
    }

    pub fn place(rect: [f32; 4], zoom: f32) {
        let z = f64::from(zoom.max(0.1));
        PANE.with_borrow_mut(|slot| {
            if let Some(pane) = slot.as_mut() {
                pane.rect = Some(rect.map(|v| f64::from(v) * z));
                apply(pane);
            }
        });
    }

    pub fn set_shown(shown: bool) {
        PANE.with_borrow_mut(|slot| {
            if let Some(pane) = slot.as_mut()
                && pane.shown != shown
            {
                pane.shown = shown;
                apply(pane);
            }
        });
    }

    pub fn reload() {
        PANE.with_borrow(|slot| {
            if let Some(pane) = slot.as_ref() {
                unsafe { pane.view.reload() };
            }
        });
    }

    pub fn close() {
        PANE.with_borrow_mut(|slot| {
            if let Some(mut pane) = slot.take() {
                drop_look(&mut pane);
                give_keys_back(&pane.view);
                pane.view.removeFromSuperview();
            }
        });
    }
}

#[cfg(not(target_os = "macos"))]
mod imp {
    pub fn available() -> bool {
        false
    }
    pub fn load(_url: &str, _origin: &str) -> bool {
        false
    }
    pub fn load_file(_path: &std::path::Path) -> bool {
        false
    }
    pub fn load_html(_html: &str) -> bool {
        false
    }
    pub fn load_look(_path: &std::path::Path) -> bool {
        false
    }
    pub fn place(_rect: [f32; 4], _zoom: f32) {}
    pub fn set_shown(_shown: bool) {}
    pub fn reload() {}
    pub fn close() {}
}

#[cfg(test)]
mod tests {
    use super::{Step, origin_of, step};

    #[test]
    fn a_page_made_here_goes_nowhere_after_its_load_and_out_only_by_a_link() {
        assert_eq!(step("about:blank", "", true, false), Step::Allow);
        assert_eq!(step("data:text/html,<script>x()</script>", "", true, false), Step::Cancel);
        assert_eq!(step("https://example.com/", "", true, false), Step::Cancel);
        assert_eq!(step("https://example.com/", "", true, true), Step::Outside);
        assert_eq!(step("https://example.com/", "", false, true), Step::Cancel);
        assert_eq!(step("http://127.0.0.1:7420/p/x", "http://127.0.0.1:7420", true, false), Step::Allow);
        assert_eq!(step("https://example.com/", "http://127.0.0.1:7420", true, false), Step::Outside);
        assert_eq!(step("file:///a/b/c.pdf", "file:///a/b/", true, false), Step::Allow);
        assert_eq!(step("file:///a/other.pdf", "file:///a/b/", false, false), Step::Cancel);
    }

    #[test]
    fn an_address_is_known_by_its_scheme_host_and_port() {
        assert_eq!(origin_of("https://Asistan.example.com/p/abc?x=1").as_deref(), Some("https://asistan.example.com"));
        assert_eq!(origin_of("http://127.0.0.1:7420/p/abc").as_deref(), Some("http://127.0.0.1:7420"));
        assert_eq!(origin_of("https://user@evil.example/p").as_deref(), Some("https://evil.example"));
        assert_eq!(origin_of("about:blank"), None);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn quick_looks_view_is_linked_in_and_answers_what_is_sent_to_it() {
        let class = objc2::runtime::AnyClass::get(c"QLPreviewView").expect("QLPreviewView");
        for sel in [objc2::sel!(initWithFrame:style:), objc2::sel!(setPreviewItem:), objc2::sel!(close)] {
            assert!(class.instance_method(sel).is_some(), "{sel:?}");
        }
    }
}
