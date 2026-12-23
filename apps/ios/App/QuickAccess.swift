import LocalAuthentication
import OrbKit
import SwiftUI
import UIKit
import WidgetKit

// MARK: - Home screen quick actions

/// The chats a press on the app's icon offers: the ones with the latest words, so the person goes straight back to
/// where they were talking.
enum QuickActions {
    static let openChat = "open-chat"
    /// The most the home screen shows comfortably.
    static let most = 4

    /// Puts the chats with the latest words on the app's icon.
    @MainActor static func update(_ store: ChatStore) {
        let recent = store.latest.values
            .filter { $0.listable }
            .sorted { $0.createdAt > $1.createdAt }
            .compactMap { m in store.chats.first { $0.id == m.chat && $0.archived != true } }
            .prefix(most)
        UIApplication.shared.shortcutItems = recent.map { chat in
            let bot = store.bots.first { $0.id == chat.bot }
            return UIApplicationShortcutItem(
                type: openChat,
                localizedTitle: bot?.name ?? chat.title,
                localizedSubtitle: bot?.name == chat.title ? nil : chat.title,
                icon: UIApplicationShortcutIcon(systemImageName: "bubble.left"),
                userInfo: ["chat": chat.id as NSString]
            )
        }
    }

    /// Opens the chat a quick action names, as a tapped notice does.
    @MainActor static func perform(_ item: UIApplicationShortcutItem) -> Bool {
        guard item.type == openChat, let chat = item.userInfo?["chat"] as? String else { return false }
        Notices.shared.opened = chat
        return true
    }
}

/// The scene's delegate, which the system tells of a quick action, at launch and while the app runs; it also puts
/// up the lock's window over the scene.
final class QuickActionScene: NSObject, UIWindowSceneDelegate {
    func scene(_ scene: UIScene, willConnectTo session: UISceneSession, options connectionOptions: UIScene.ConnectionOptions) {
        if let scene = scene as? UIWindowScene {
            MainActor.assumeIsolated { AppLock.shared.attach(scene) }
        }
        if let item = connectionOptions.shortcutItem {
            Task { @MainActor in _ = QuickActions.perform(item) }
        }
    }

    func windowScene(_ windowScene: UIWindowScene, performActionFor shortcutItem: UIApplicationShortcutItem) async -> Bool {
        await QuickActions.perform(shortcutItem)
    }
}

// MARK: - Face ID lock

/// Asks for Face ID (or the phone's code) each time the app comes back to the screen, when the person turned that on,
/// so someone holding the unlocked phone does not read the chats. The cover is a window of its own above the app's,
/// so it also hides the sheets open over a chat, and the app switcher's picture of it.
@MainActor @Observable
final class AppLock {
    static let shared = AppLock()
    /// Kept with the app group, so the share extension asks too before it lists the bots.
    static let defaults = UserDefaults(suiteName: SealKeyStore.group) ?? .standard
    static let key = "lockWithFaceID"

    var on: Bool {
        didSet {
            Self.defaults.set(on, forKey: Self.key)
            // The widgets hide the bots' words while the lock is on.
            WidgetCenter.shared.reloadAllTimelines()
        }
    }
    /// The app may not be shown until the person proves who they are.
    private(set) var locked: Bool
    private(set) var asking = false
    /// The app left the screen while locked on: it asks once it is back, and only then, since the question itself
    /// takes the app off the screen for a moment and a refused one must not ask again and again.
    private var askOnReturn: Bool
    private var window: UIWindow?
    private var listening: [any NSObjectProtocol] = []

    private init() {
        let on = Self.defaults.bool(forKey: Self.key)
        self.on = on
        locked = on
        askOnReturn = on
    }

    /// What the phone can lock with, named for the person; none when it has no face, finger or code set.
    static var method: String? {
        let context = LAContext()
        guard context.canEvaluatePolicy(.deviceOwnerAuthentication, error: nil) else { return nil }
        switch context.biometryType {
        case .faceID: return "Face ID"
        case .touchID: return "Touch ID"
        case .opticID: return "Optic ID"
        default: return String(localized: "Passcode")
        }
    }

    /// Asks the person to prove they are the phone's owner. A phone that has nothing to ask with any more, its code
    /// taken off since the lock was turned on, lets them in: the lock would otherwise keep them out for good.
    static func prove() async -> Bool {
        let context = LAContext()
        guard context.canEvaluatePolicy(.deviceOwnerAuthentication, error: nil) else { return true }
        return (try? await context.evaluatePolicy(.deviceOwnerAuthentication, localizedReason: String(localized: "Unlock OpenRustBot"))) ?? false
    }

    func attach(_ scene: UIWindowScene) {
        let window = UIWindow(windowScene: scene)
        window.windowLevel = .alert + 1
        let host = UIHostingController(rootView: LockCover(lock: self))
        host.view.backgroundColor = .clear
        window.rootViewController = host
        self.window = window
        // The system may let a scene go and connect a new one while the app runs: only the latest is listened to.
        let center = NotificationCenter.default
        listening.forEach(center.removeObserver)
        listening = [
            center.addObserver(forName: UIScene.willDeactivateNotification, object: scene, queue: .main) { _ in
                MainActor.assumeIsolated { self.left() }
            },
            center.addObserver(forName: UIScene.didEnterBackgroundNotification, object: scene, queue: .main) { _ in
                MainActor.assumeIsolated { self.wentAway() }
            },
            center.addObserver(forName: UIScene.didActivateNotification, object: scene, queue: .main) { _ in
                MainActor.assumeIsolated { self.cameBack() }
            },
        ]
        show(locked)
    }

    private func show(_ covered: Bool) {
        window?.isHidden = !covered
    }

    /// The app is about to leave the screen, or something passes over it: the cover goes up now, before the app
    /// switcher takes its picture.
    private func left() {
        if on && !asking { show(true) }
    }

    private func wentAway() {
        guard on else { return }
        locked = true
        askOnReturn = true
    }

    private func cameBack() {
        guard on, locked else { return show(false) }
        show(true)
        if askOnReturn {
            askOnReturn = false
            Task { await ask() }
        }
    }

    func ask() async {
        guard !asking else { return }
        asking = true
        let proved = await Self.prove()
        asking = false
        if proved {
            locked = false
            show(false)
        }
    }
}

/// What covers the app while it is locked: the mark, and a way to ask again after a refused or cancelled question.
private struct LockCover: View {
    let lock: AppLock

    var body: some View {
        ZStack {
            Palette.background.ignoresSafeArea()
            VStack(spacing: 16) {
                Mark()
                Button(String(localized: "Unlock")) { Task { await lock.ask() } }
                    .buttonStyle(SoftButton())
                    .opacity(lock.locked && !lock.asking ? 1 : 0)
            }
        }
    }
}

/// The settings' switch for the lock, where the phone has something to lock with.
struct LockSection: View {
    @State private var lock = AppLock.shared

    var body: some View {
        if let method = AppLock.method {
            PageSection(
                title: String(localized: "Privacy"),
                footer: String(localized: "OpenRustBot asks for \(method) each time it comes back to the screen.")
            ) {
                ToggleRow(label: String(localized: "Lock with \(method)"), isOn: Binding(get: { lock.on }, set: { want in
                    // Turning it off is proven first, so someone holding the phone cannot.
                    if want { lock.on = true } else { Task { if await AppLock.prove() { lock.on = false } } }
                }))
            }
        }
    }
}
