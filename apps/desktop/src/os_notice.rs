//! The computer's own notifications: a bot's answer or a question waiting for the person, while the window is in the
//! background. The window in front marks what is new and what waits itself, whatever chat it shows; one left open beside
//! the app the person works in, as on a second display, shows them the chat open in it. Pressing one brings the window up
//! on that chat. Which ones come follows the Mac's level in Settings › Bildirimler and the bots muted there.
//!
//! macOS keeps notifications by the app's bundle, so a program run bare (a debug build, a headless run) shows none.

use crate::screen_native::Window;
use std::sync::OnceLock;

/// What the window does when a notification is pressed: brings itself up on the chat it names.
type Opener = Box<dyn Fn(String) + Send + Sync>;
static OPEN: OnceLock<Opener> = OnceLock::new();

/// Sets what pressing a notification does, and asks the person once whether this app may notify.
pub fn start(open: impl Fn(String) + Send + Sync + 'static) {
    let _ = OPEN.set(Box::new(open));
    imp::start();
}

/// Shows a notification titled `title` saying `body`; pressing it opens `chat`. `id` replaces an earlier one of the
/// same id instead of adding another.
pub fn post(id: &str, title: &str, body: &str, chat: &str) {
    imp::post(id, title, body, chat);
}

/// Whether this app can show notifications at all.
pub fn available() -> bool {
    imp::available()
}

/// Whether the system puts this app's notifications on the screen, as last heard from it; asks it again for next time.
pub fn allowed() -> bool {
    imp::allowed()
}

fn opened(chat: String) {
    if let Some(open) = OPEN.get() {
        open(chat);
    }
}

/// A notification's body: the words on one line, cut where they would not fit a banner anyway.
pub fn body(words: &str) -> String {
    let line = words.split_whitespace().collect::<Vec<_>>().join(" ");
    const MAX: usize = 180;
    if line.chars().count() <= MAX {
        return line;
    }
    let mut cut: String = line.chars().take(MAX - 1).collect();
    cut.push('…');
    cut
}

/// What a notification says of a bot's answer; none when it tells the person nothing. An answer that ends with only the
/// quiet word is taken out of the chat right after it comes, with any notes the bot wrote on its way there. One that was
/// stopped or cut is no answer, and what bots write `between` themselves is told of only when it failed.
fn answer_words(message: &protocol::ChatMessage, between: bool) -> Option<String> {
    use protocol::MessageStatus::{Done, Failed};
    use protocol::quiet::{is_quiet, without_quiet};
    let (parts, error) = (&message.parts, message.error.as_deref());
    if !(message.status == Failed || message.status == Done && !between) {
        return None;
    }
    let last = parts.iter().rev().find_map(|p| match p {
        protocol::Part::Text { text } if !text.trim().is_empty() => Some(text.as_str()),
        _ => None,
    });
    if error.is_none() && last.is_some_and(is_quiet) {
        return None;
    }
    let words = crate::plain(parts);
    let words = Some(without_quiet(&words)).filter(|w| !w.trim().is_empty()).or(error)?;
    (!words.trim().is_empty()).then(|| words.to_owned())
}

/// Whether `message` is one bot's to another in the chat `asker` writes to its bot in, with the messages `before` it. The
/// person does not read that chat: the bot that asked tells them what came of it. An answer to their own words there is
/// theirs. A newer server says `hushed` of these; this is for one that does not.
fn between_bots(asker: Option<&str>, message: &protocol::ChatMessage, before: &[protocol::ChatMessage]) -> bool {
    use protocol::Author;
    let (Some(asker), Author::Bot { id: author, .. }) = (asker, &message.author) else { return false };
    let asked = before.iter().rev().find(|m| match &m.author {
        Author::Bot { id, .. } => id != author,
        Author::Person { .. } => true,
        _ => false,
    });
    author == asker || !asked.is_some_and(|m| matches!(m.author, Author::Person { .. }))
}

/// Whether the person sees news of `chat` without a notification: in the window in front, which marks it beside whatever
/// chat it shows, in the chat open on the `dock`, which is over whatever app is in front, or in the chat `open` in a
/// window that is `uncovered` while they work at the computer in another app. The news of other chats is only a mark
/// there, easily missed from another app.
fn in_sight(window_in_front: bool, dock: Option<&str>, open: Option<&str>, uncovered: impl FnOnce() -> bool, chat: &str) -> bool {
    window_in_front || dock == Some(chat) || open == Some(chat) && uncovered()
}

/// Whether this app's window is on screen with no other over any part of it, in `windows` from the front to the back. A
/// part showing beside another window is not enough: what just came may be under that one. Not among them (closed,
/// minimized, on another space, or a system that does not tell), it is not.
fn uncovered(windows: &[Window]) -> bool {
    let area = |w: &Window| w.frame.w * w.frame.h;
    let largest = windows.iter().enumerate().filter(|(_, w)| w.own).max_by(|(_, a), (_, b)| area(a).total_cmp(&area(b)));
    let Some((at, window)) = largest else { return false };
    !windows.iter().take(at).any(|over| over.frame.overlaps(&window.frame))
}

#[cfg(target_os = "macos")]
mod imp {
    use objc2::rc::Retained;
    use objc2::runtime::{NSObject, NSObjectProtocol, ProtocolObject};
    use objc2::{AllocAnyThread, define_class, msg_send};
    use objc2_foundation::{NSBundle, NSString};
    use objc2_user_notifications::{
        UNAlertStyle, UNAuthorizationOptions, UNAuthorizationStatus, UNMutableNotificationContent, UNNotification,
        UNNotificationPresentationOptions, UNNotificationRequest, UNNotificationResponse, UNNotificationSettings, UNNotificationSound,
        UNUserNotificationCenter, UNUserNotificationCenterDelegate,
    };
    use std::ptr::NonNull;
    use std::sync::OnceLock;
    use std::sync::atomic::{AtomicBool, Ordering};

    define_class!(
        #[unsafe(super(NSObject))]
        #[name = "OpenRustBotNoticeDelegate"]
        #[ivars = ()]
        struct Delegate;

        unsafe impl NSObjectProtocol for Delegate {}

        unsafe impl UNUserNotificationCenterDelegate for Delegate {
            // Shown while the app is in front too: what to tell is decided before posting, and the app may be
            // in front with its window closed.
            #[unsafe(method(userNotificationCenter:willPresentNotification:withCompletionHandler:))]
            fn will_present(&self, _center: &UNUserNotificationCenter, _n: &UNNotification, handler: &block2::DynBlock<dyn Fn(UNNotificationPresentationOptions)>) {
                handler.call((UNNotificationPresentationOptions::Banner | UNNotificationPresentationOptions::Sound | UNNotificationPresentationOptions::List,));
            }

            #[unsafe(method(userNotificationCenter:didReceiveNotificationResponse:withCompletionHandler:))]
            fn did_receive(&self, _center: &UNUserNotificationCenter, response: &UNNotificationResponse, handler: &block2::DynBlock<dyn Fn()>) {
                let chat = response.notification().request().content().threadIdentifier().to_string();
                if !chat.is_empty() {
                    super::opened(chat);
                }
                handler.call(());
            }
        }
    );

    /// The delegate lives as long as the app: the centre holds it weakly.
    static DELEGATE: OnceLock<DelegateCell> = OnceLock::new();
    struct DelegateCell(Retained<Delegate>);
    // SAFETY: set once and only read by the notification centre, which calls it on the main thread.
    unsafe impl Send for DelegateCell {}
    unsafe impl Sync for DelegateCell {}

    /// A bundle id is what the notification centre keys an app by; without one asking for it throws.
    pub fn available() -> bool {
        !rune::is_headless() && NSBundle::mainBundle().bundleIdentifier().is_some()
    }

    pub fn start() {
        if !available() {
            return;
        }
        let center = UNUserNotificationCenter::currentNotificationCenter();
        let delegate = DELEGATE.get_or_init(|| {
            let this = Delegate::alloc().set_ivars(());
            DelegateCell(unsafe { msg_send![super(this), init] })
        });
        center.setDelegate(Some(ProtocolObject::from_ref(&*delegate.0)));
        ask(&center);
    }

    static ALLOWED: AtomicBool = AtomicBool::new(false);

    /// The system asks the person the first time only.
    fn ask(center: &UNUserNotificationCenter) {
        let done = block2::RcBlock::new(|_granted: objc2::runtime::Bool, _error: *mut objc2_foundation::NSError| read());
        center.requestAuthorizationWithOptions_completionHandler(UNAuthorizationOptions::Alert | UNAuthorizationOptions::Sound, &done);
    }

    /// Reads what the person chose in the system's settings. Permission alone is not enough: with the alert style set
    /// to none, a notification only goes to the list nobody is looking at.
    fn read() {
        let done = block2::RcBlock::new(|settings: NonNull<UNNotificationSettings>| {
            // SAFETY: the centre hands over a settings object that lives for the call.
            let settings = unsafe { settings.as_ref() };
            let shown = settings.authorizationStatus() == UNAuthorizationStatus::Authorized && settings.alertStyle() != UNAlertStyle::None;
            ALLOWED.store(shown, Ordering::Relaxed);
        });
        UNUserNotificationCenter::currentNotificationCenter().getNotificationSettingsWithCompletionHandler(&done);
    }

    pub fn allowed() -> bool {
        if !available() {
            return false;
        }
        read();
        ALLOWED.load(Ordering::Relaxed)
    }

    pub fn post(id: &str, title: &str, body: &str, chat: &str) {
        if !available() {
            return;
        }
        let content = UNMutableNotificationContent::new();
        content.setTitle(&NSString::from_str(title));
        content.setBody(&NSString::from_str(body));
        content.setThreadIdentifier(&NSString::from_str(chat));
        content.setSound(Some(&UNNotificationSound::defaultSound()));
        let request = UNNotificationRequest::requestWithIdentifier_content_trigger(&NSString::from_str(id), &content, None);
        UNUserNotificationCenter::currentNotificationCenter().addNotificationRequest_withCompletionHandler(&request, None);
    }
}

/// Windows shows toasts and Linux asks the desktop's notification service. On Linux the first question waits for the
/// session bus, up to a few seconds, so it is asked away from the window's thread and notifications start once it
/// answered.
#[cfg(not(target_os = "macos"))]
mod imp {
    use std::sync::atomic::{AtomicBool, Ordering};

    static READY: AtomicBool = AtomicBool::new(false);
    static ALLOWED: AtomicBool = AtomicBool::new(false);

    pub fn available() -> bool {
        READY.load(Ordering::Relaxed)
    }

    pub fn allowed() -> bool {
        // The system may take a moment to answer, and the caller must not wait for it.
        std::thread::spawn(read);
        available() && ALLOWED.load(Ordering::Relaxed)
    }

    /// Whether the person turned this app's notifications, or all of them, off in the system's settings.
    fn read() {
        rune_notify::permission(|p| ALLOWED.store(p.is_allowed(), Ordering::Relaxed));
    }

    pub fn start() {
        if rune::is_headless() {
            return;
        }
        // Windows names each toast and keys the app's notifications by this id; Linux takes it as the desktop entry.
        let _ = rune_notify::register(&rune_notify::Identity::new("com.openrustbot.desktop", "OpenRustBot"));
        rune_notify::on_click(|click| {
            if let Some(chat) = click.get("chat").filter(|chat| !chat.is_empty()) {
                super::opened(chat.to_string());
            }
        });
        std::thread::spawn(|| {
            READY.store(rune_notify::available(), Ordering::Relaxed);
            read();
        });
    }

    pub fn post(id: &str, title: &str, body: &str, chat: &str) {
        if !available() {
            return;
        }
        let notice = rune_notify::Notification::new(id, title).body(body).info("chat", chat).sound(true);
        rune_notify::post(&notice);
    }
}

#[cfg(test)]
mod tests {
    use super::{answer_words, between_bots, in_sight, uncovered};
    use crate::screen_native::{Frame, Window};
    use protocol::{Author, ChatMessage, MessageStatus, Part};

    fn say(words: &str) -> Part {
        Part::Text { text: words.into() }
    }

    fn message(parts: Vec<Part>, status: MessageStatus, error: Option<&str>) -> ChatMessage {
        ChatMessage {
            id: "m".into(),
            chat: "c".into(),
            author: Author::Bot { id: "b".into(), name: "Bora".into() },
            parts,
            created_at: 1,
            turn: None,
            client_nonce: None,
            status,
            error: error.map(str::to_owned),
            reaction: None,
            reply_to: None,
            event: None,
        }
    }

    #[test]
    fn an_answer_with_nothing_to_tell_makes_no_notification() {
        let told = |parts: Vec<Part>| answer_words(&message(parts, MessageStatus::Done, None), false);
        let step = Part::Tool { id: "t".into(), name: "Read".into(), status: protocol::ToolStatus::Completed, title: None, error: None };
        assert_eq!(told(vec![say("NO_REPLY")]), None);
        assert_eq!(told(vec![say("Looking at the file."), step, say("\n\nNO_REPLY.")]), None, "the notes go with it");
        assert_eq!(told(vec![say("The report.\n\nNO_REPLY")]).as_deref(), Some("The report."));
        assert_eq!(told(vec![say("NO_REPLY is the word.")]).as_deref(), Some("NO_REPLY is the word."));
        assert_eq!(told(vec![]), None);
        let failed = message(vec![say("NO_REPLY")], MessageStatus::Failed, Some("It broke."));
        assert_eq!(answer_words(&failed, false).as_deref(), Some("It broke."), "a failure is told");
    }

    #[test]
    fn a_cut_answer_and_what_bots_write_to_each_other_make_no_notification() {
        let of = |status, error, between| answer_words(&message(vec![say("Half")], status, error), between);
        assert_eq!(of(MessageStatus::Stopped, None, false), None, "the person stopped it");
        assert_eq!(of(MessageStatus::Interrupted, None, false), None);
        assert_eq!(of(MessageStatus::Done, None, true), None, "the bot that asked passes on what matters");
        assert!(of(MessageStatus::Failed, Some("no"), true).is_some(), "nobody else tells of it");
        assert!(of(MessageStatus::Done, None, false).is_some());
    }

    #[test]
    fn an_answer_to_the_person_where_bots_write_to_each_other_is_theirs() {
        let by = |author: Author| ChatMessage { author, ..message(vec![say("Hi")], MessageStatus::Done, None) };
        let bot = |id: &str| by(Author::Bot { id: id.into(), name: id.into() });
        let person = by(Author::Person { id: "p".into(), name: "Ada".into() });
        let asker = Some("asker");
        assert!(between_bots(asker, &bot("asker"), std::slice::from_ref(&person)), "what the bot writes to the other");
        assert!(between_bots(asker, &bot("b"), &[person.clone(), bot("b"), bot("asker")]));
        assert!(between_bots(asker, &bot("b"), &[]), "nothing says the person wrote there");
        assert!(!between_bots(asker, &bot("b"), &[bot("asker"), bot("b"), person.clone()]));
        assert!(!between_bots(None, &bot("b"), &[]), "the person's own chat");
    }

    #[test]
    fn the_window_in_front_shows_the_news_of_every_chat_itself() {
        let asked = || panic!("the windows are looked at only for the chat open in one behind");
        assert!(in_sight(true, None, None, asked, "c"));
        assert!(in_sight(true, Some("other"), Some("other"), asked, "c"));
        assert!(!in_sight(false, None, None, asked, "c"), "in the background the person sees nothing of it");
        assert!(in_sight(false, Some("c"), None, asked, "c"), "the chat on the dock is over the other app");
        assert!(!in_sight(false, Some("other"), None, asked, "c"));
    }

    #[test]
    fn the_chat_open_in_a_window_beside_the_app_in_front_is_seen_there() {
        assert!(in_sight(false, None, Some("c"), || true, "c"));
        assert!(!in_sight(false, None, Some("c"), || false, "c"), "another window is over it");
        assert!(!in_sight(false, None, Some("other"), || true, "c"), "a mark beside another chat is missed from there");
    }

    #[test]
    fn a_window_counts_as_seen_only_with_nothing_over_it() {
        let window = |own, x, y, w, h| Window { pid: 1, frame: Frame { x, y, w, h }, app: String::new(), own };
        let ours = window(true, 0.0, 33.0, 1512.0, 884.0);
        let other_display = window(false, -353.0, -1410.0, 2560.0, 1410.0);
        let same_place = window(false, 0.0, 33.0, 1512.0, 884.0);
        assert!(uncovered(&[other_display.clone(), ours.clone(), same_place.clone()]), "what is behind it hides nothing");
        assert!(!uncovered(&[same_place.clone(), ours.clone()]));
        assert!(!uncovered(&[window(false, 1400.0, 500.0, 600.0, 500.0), ours.clone()]), "over a part of it");
        assert!(uncovered(&[window(false, 1512.0, 33.0, 600.0, 884.0), ours.clone()]), "side by side");
        assert!(!uncovered(&[window(true, 10.0, 40.0, 200.0, 100.0), ours]), "a small one of our own over it");
        assert!(!uncovered(&[other_display, same_place]), "closed, minimized or on another space");
        assert!(!uncovered(&[]), "a system that does not tell");
    }

    #[test]
    fn a_long_answer_is_cut_to_one_banner_line() {
        assert_eq!(super::body("Tamam,\n\nhallettim."), "Tamam, hallettim.");
        let long = "kelime ".repeat(60);
        let cut = super::body(&long);
        assert_eq!(cut.chars().count(), 180);
        assert!(cut.ends_with('…'));
    }
}

/// A notification to show once its event is in the store.
pub(crate) struct Notice {
    id: String,
    title: String,
    body: String,
    chat: String,
}

impl crate::Host {
    /// The notification `event` makes, if any: a bot's new answer or a new question, not seen where it lands, from a
    /// bot not muted, at the level this computer asks for. Read before the event is applied, so a message already
    /// known (a catch-up, an edit) makes none.
    pub(crate) fn notice_for(&self, event: &protocol::ServerMsg) -> Option<Notice> {
        use crate::prefs::Notify;
        use protocol::{Author, CardSpec, CardState, ServerMsg};
        if self.prefs.notify == Notify::Off || !available() {
            return None;
        }
        let open = self.chat_on_screen();
        let in_sight = |chat: &str| {
            // Nobody reads a window left open on an empty desk: what comes then is kept as a notification.
            let uncovered = || crate::at_computer::here() && uncovered(&crate::screen_native::windows());
            in_sight(self.window_focused, crate::bot_dock::shown().as_deref(), open, uncovered, chat)
        };
        // Work a bot does in a thread of its own is not the person's to be called to.
        let aside = |chat: &str| self.store.chats().iter().find(|c| c.id == chat).is_none_or(|c| c.thread_of.is_some());
        match event {
            ServerMsg::Message { message, about, hushed, .. } => {
                if *hushed {
                    return None;
                }
                let Author::Bot { id: bot, name } = &message.author else { return None };
                let new = message.created_at > self.started_ms && !self.store.messages(&message.chat).iter().any(|m| m.id == message.id);
                let about = crate::notices::about(message, *about, self.store.messages(&message.chat));
                if !new || self.prefs.notify != Notify::All || self.is_muted(bot) || !self.hears_of(about, bot) || in_sight(&message.chat) || aside(&message.chat) {
                    return None;
                }
                let asker = self.store.chats().iter().find(|c| c.id == message.chat).and_then(|c| c.from_bot.as_deref());
                let words = answer_words(message, between_bots(asker, message, self.store.messages(&message.chat)))?;
                Some(Notice { id: message.id.clone(), title: name.clone(), body: body(&words), chat: message.chat.clone() })
            }
            ServerMsg::Card { card, .. } => {
                let asks = match &card.spec {
                    CardSpec::Question { questions } => questions.first().map(|q| q.question.clone()),
                    CardSpec::Form { title, .. } => Some(title.clone()),
                    _ => None,
                }?;
                let new = card.created_at > self.started_ms && self.store.card(&card.id).is_none();
                // An approval is the server's own question, with this id.
                let approval = matches!(&card.spec, CardSpec::Question { questions } if matches!(questions.as_slice(), [only] if only.id == "approval"));
                if !self.hears_of(if approval { protocol::NoticeKind::Approval } else { protocol::NoticeKind::Question }, &card.bot) {
                    return None;
                }
                // A card asked between bots shows where the person reads, and is told from there.
                if !new || card.state != CardState::Pending || in_sight(card.place()) || aside(card.place()) {
                    return None;
                }
                let bot = self.store.bots().iter().find(|b| b.id == card.bot).map(|b| b.name.clone()).unwrap_or_default();
                let title = crate::text::t!("os_notice_waits", bot = bot);
                Some(Notice { id: card.id.clone(), title, body: body(&asks), chat: card.place().to_owned() })
            }
            _ => None,
        }
    }

    /// The chat the window draws, when nothing it opened lies over it.
    fn chat_on_screen(&self) -> Option<&str> {
        let hidden = self.screen != crate::panels::Screen::Chat || self.media.viewer.is_open() || crate::arriving::shown(self);
        self.chat.as_deref().filter(|_| !hidden)
    }

    pub(crate) fn show_notice(&self, notice: Notice) {
        post(&notice.id, &notice.title, &notice.body, &notice.chat);
    }
}
