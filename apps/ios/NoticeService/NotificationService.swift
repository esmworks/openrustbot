import OrbKit
import UserNotifications
import WidgetKit

/// Opens a notice's sealed words before it is shown. The relay that carried it only had the sealed text and its own
/// plain words ("A new answer"); without this phone's key the notice is shown with those.
final class NotificationService: UNNotificationServiceExtension {
    override func didReceive(_ request: UNNotificationRequest, withContentHandler contentHandler: @escaping (UNNotificationContent) -> Void) {
        guard let content = request.content.mutableCopy() as? UNMutableNotificationContent else {
            contentHandler(request.content)
            return
        }
        if let sealed = content.userInfo["sealed"] as? String, let key = SealKeyStore.load(),
           let opened = NoticeSeal.open(sealed, key: key) {
            content.title = opened.title
            content.body = opened.body
            if let chat = opened.chat { waits(chat, opened, on: content) }
        }
        contentHandler(content)
    }

    /// The chat waits to be read: the widgets show its words, and the app's icon how many chats wait. The number is
    /// worked out here, so the relay that carries the notice is not told how many there are.
    private func waits(_ chat: String, _ opened: OpenedNotice, on content: UNMutableNotificationContent) {
        guard var glance = Glance.load() else { return }
        glance.heard(chat: chat, words: opened.body, at: Int64(Date().timeIntervalSince1970 * 1000))
        glance.save()
        content.badge = NSNumber(value: glance.unread.count)
        WidgetCenter.shared.reloadAllTimelines()
    }
}
