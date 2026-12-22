import Observation
import OrbKit
import UserNotifications
import WidgetKit

/// The bots muted now, as the list last read them: their words wait without being counted, as they send no notice.
@MainActor
@Observable
final class Muted {
    static let shared = Muted()
    var bots: Set<String> = []
}

/// The app's side of what is seen without it: the widgets' bots and the number on the app's icon.
@MainActor
enum Glances {
    static func publish(server: SavedServer, store: ChatStore, me: String?, latestChat: (String) -> String?) {
        let bots = store.bots
            .filter { $0.archived != true }
            .compactMap { bot -> Glance.Bot? in
                guard let chat = latestChat(bot.id) else { return nil }
                let last = store.latest[chat]
                return Glance.Bot(id: bot.id, name: bot.name, color: bot.color, chat: chat,
                                  words: last.map { previewLine($0, me: me) } ?? "", at: last?.createdAt ?? 0)
            }
        // What bots say to each other is not waiting for the person, and a chat they wrote in last was read, if on
        // another device.
        let waiting = store.unread.filter { id in
            guard let chat = store.chats.first(where: { $0.id == id }), chat.archived != true, chat.fromBot == nil, !Muted.shared.bots.contains(chat.bot) else { return false }
            if case .person(let author)? = store.latest[id]?.author, author.id == me { return false }
            return true
        }
        let glance = Glance(server: server.id, bots: bots, unread: waiting)
        guard glance.save() else { return }
        WidgetCenter.shared.reloadAllTimelines()
        UNUserNotificationCenter.current().setBadgeCount(waiting.count)
    }

    /// The chats notices told of while the app was away are marked in its list.
    static func takeUp(server: SavedServer, store: ChatStore) {
        guard let glance = Glance.load(), glance.server == server.id else { return }
        store.markUnread(glance.unread)
    }

    static func forget(server: String) {
        guard Glance.load()?.server == server else { return }
        Glance.forget()
        WidgetCenter.shared.reloadAllTimelines()
        UNUserNotificationCenter.current().setBadgeCount(0)
    }
}
