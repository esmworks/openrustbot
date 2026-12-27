import ActivityKit
import OrbKit
import SwiftUI
import UIKit
import UserNotifications

/// What the app knows of notices: the phone's APNs token once Apple gives it, the chat a tapped notice asks to open,
/// and the chat on screen, whose own notices are not shown over it.
@MainActor
@Observable
final class Notices {
    static let shared = Notices()

    var token: Data?
    var opened: String?
    var visibleChat: String? {
        didSet { if let visibleChat, visibleChat != oldValue { clear(visibleChat) } }
    }
    /// Whether the person said no to notices; Settings then points to the phone's own settings.
    var refused = false

    /// Asks once for permission, then for a token; the person's answer is kept by the system.
    func ask() async {
        let center = UNUserNotificationCenter.current()
        let granted = (try? await center.requestAuthorization(options: [.alert, .sound, .badge])) ?? false
        refused = !granted
        if granted { UIApplication.shared.registerForRemoteNotifications() }
    }

    /// Gives the server the token and this phone's seal key, and answers the entry the server made for the phone.
    /// Done on every start: the token can change, and the server keeps the level the person chose.
    func register(with api: Api) async -> String? {
        guard let token else { return nil }
        // A server linked to openrustbot.com reaches the phone through the account, which takes the token from the
        // phone's own sign-in; the server is told it too, to name the phone by it.
        let account = AccountKeys.load()
        if account.signIn != nil {
            try? await account.client.registerPush(token: NoticeSeal.hex(token), language: Api.language)
        }
        let phone = PushRegister(token: NoticeSeal.hex(token), sealKey: NoticeSeal.base64url(SealKeyStore.make()),
                                 name: UIDevice.current.name, lang: Api.language)
        return try? await api.registerPush(phone).id
    }

    /// The chat on screen stays so while the app is away, so the notices that came meanwhile go as it comes back.
    func clearVisible() {
        if let visibleChat { clear(visibleChat) }
    }

    /// A chat's notices left in Notification Center go once the chat is on screen: what they said is read there.
    private func clear(_ chat: String) {
        Task {
            let center = UNUserNotificationCenter.current()
            let ids = await center.deliveredNotifications()
                .filter { Notices.chat(of: $0.request.content) == chat }
                .map(\.request.identifier)
            if !ids.isEmpty { center.removeDeliveredNotifications(withIdentifiers: ids) }
        }
    }

    /// The chat a notice is about: `chat` from the server's own account service, `threadId` from openrustbot.com's.
    nonisolated static func chat(of content: UNNotificationContent) -> String? {
        content.userInfo["chat"] as? String ?? content.userInfo["threadId"] as? String
    }

    /// A phone that leaves its last server forgets the key, so a server it pairs with next gets a new one.
    func forget() {
        SealKeyStore.delete()
    }
}

final class PushDelegate: NSObject, UIApplicationDelegate, UNUserNotificationCenterDelegate {
    func application(_ application: UIApplication, didFinishLaunchingWithOptions launchOptions: [UIApplication.LaunchOptionsKey: Any]? = nil) -> Bool {
        UNUserNotificationCenter.current().delegate = self
        CrashWatch.shared.start()
        return true
    }

    /// The scene's delegate hears the quick actions pressed on the app's icon.
    func application(_ application: UIApplication, configurationForConnecting session: UISceneSession, options: UIScene.ConnectionOptions) -> UISceneConfiguration {
        let configuration = UISceneConfiguration(name: nil, sessionRole: session.role)
        configuration.delegateClass = QuickActionScene.self
        return configuration
    }

    func application(_ application: UIApplication, didRegisterForRemoteNotificationsWithDeviceToken deviceToken: Data) {
        Notices.shared.token = deviceToken
    }

    func application(_ application: UIApplication, didFailToRegisterForRemoteNotificationsWithError error: Error) {}

    /// A notice for the chat already on screen is not shown over it.
    nonisolated func userNotificationCenter(_ center: UNUserNotificationCenter, willPresent notification: UNNotification) async -> UNNotificationPresentationOptions {
        let chat = Notices.chat(of: notification.request.content)
        let visible = await MainActor.run { Notices.shared.visibleChat }
        return chat != nil && chat == visible ? [] : [.banner, .list, .sound]
    }

    nonisolated func userNotificationCenter(_ center: UNUserNotificationCenter, didReceive response: UNNotificationResponse) async {
        guard let chat = Notices.chat(of: response.notification.request.content) else { return }
        await MainActor.run { Notices.shared.opened = chat }
    }
}

/// A chat's work on the Lock Screen while it runs. The phone starts it when the person sends a message; the server
/// moves it on and ends it with the turn.
enum TurnActivity {
    @MainActor
    static func start(chat: String, bot: String, api: Api) {
        guard ActivityAuthorizationInfo().areActivitiesEnabled else { return }
        if Activity<TurnAttributes>.activities.contains(where: { $0.attributes.chat == chat && $0.activityState == .active }) { return }
        let since = Date()
        let state = TurnAttributes.ContentState(phase: "working", since: since.timeIntervalSince1970)
        guard let activity = try? Activity.request(attributes: TurnAttributes(bot: bot, chat: chat),
                                                   content: .init(state: state, staleDate: nil), pushType: .token)
        else { return }
        Task { @MainActor in
            for await token in activity.pushTokenUpdates {
                let started = try? await api.startActivity(chat: chat, ActivityStart(token: NoticeSeal.hex(token), since: Int64(since.timeIntervalSince1970 * 1000)))
                // A server that cannot move it on would leave it "working" forever.
                if started?.pushing != true {
                    await end(id: activity.id)
                    return
                }
            }
        }
    }

    /// Found again by its id off the main actor, since an `Activity` cannot be handed across.
    nonisolated static func end(id: String) async {
        for activity in Activity<TurnAttributes>.activities where activity.id == id {
            await activity.end(nil, dismissalPolicy: .immediate)
        }
    }
}
