import Foundation

/// The open server's bots as they are seen without the app: on the home and lock screens and in the number on the
/// app's icon. The app writes it as its list changes; the notification extension adds what a notice says while the app
/// is away.
public struct Glance: Codable, Sendable, Equatable {
    public struct Bot: Codable, Sendable, Equatable, Identifiable {
        public var id: String
        public var name: String
        /// `#rrggbb`, for the round mark beside the name.
        public var color: String?
        /// The bot's chat with the latest words, which a press opens.
        public var chat: String
        public var words: String
        /// When the words were written, unix milliseconds.
        public var at: Int64

        public init(id: String, name: String, color: String?, chat: String, words: String, at: Int64) {
            self.id = id
            self.name = name
            self.color = color
            self.chat = chat
            self.words = words
            self.at = at
        }
    }

    public static let version = 1
    /// More than the largest widget shows.
    public static let most = 12
    /// The longest a line is kept, more than a widget has room for.
    static let longest = 200

    public var version: Int
    public var server: String
    /// The bots with a chat, the ones with the latest words first.
    public var bots: [Bot]
    /// The chats with words the person has not opened, a group's among them.
    public var unread: Set<String>

    public init(server: String, bots: [Bot], unread: Set<String>) {
        version = Self.version
        self.server = server
        self.bots = bots.sorted { $0.at > $1.at }.prefix(Self.most).map { bot in
            var bot = bot
            bot.words = String(bot.words.prefix(Self.longest))
            return bot
        }
        self.unread = unread
    }

    /// Takes what a notice said of `chat`. A chat of no bot kept here still counts.
    public mutating func heard(chat: String, words: String, at: Int64) {
        unread.insert(chat)
        guard let i = bots.firstIndex(where: { $0.chat == chat }) else { return }
        bots[i].words = String(words.prefix(Self.longest))
        bots[i].at = at
        bots.sort { $0.at > $1.at }
    }

    /// The bots with something to read first, then the ones with the latest words.
    public var ordered: [Bot] {
        bots.filter { unread.contains($0.chat) } + bots.filter { !unread.contains($0.chat) }
    }

    static let file = "glance.json"

    public static func load(from folder: URL? = ShareQueue.container) -> Glance? {
        guard let url = folder?.appendingPathComponent(file), let data = try? Data(contentsOf: url),
              let glance = try? JSONDecoder().decode(Glance.self, from: data), glance.version == version
        else { return nil }
        return glance
    }

    /// Whether anything was written: what is there already is left alone, so the widgets are not drawn again for it.
    @discardableResult
    public func save(to folder: URL? = ShareQueue.container) -> Bool {
        guard let url = folder?.appendingPathComponent(Self.file), Self.load(from: folder) != self,
              let data = try? JSONEncoder().encode(self) else { return false }
        return (try? data.write(to: url, options: [.atomic, .completeFileProtectionUntilFirstUserAuthentication])) != nil
    }

    public static func forget() {
        guard let url = ShareQueue.container?.appendingPathComponent(file) else { return }
        try? FileManager.default.removeItem(at: url)
    }

    /// The person locks the app with their face or code, so its words are not shown outside it either.
    public static var locked: Bool {
        UserDefaults(suiteName: SealKeyStore.group)?.bool(forKey: "lockWithFaceID") == true
    }
}

/// A chat the app is asked to open by something that is not one of its screens, such as a control. The code that asks
/// is also built into the widgets, which have none of the app's screens, so the app says here what opening means.
@MainActor
public enum Opening {
    public static var open: (String) -> Void = { _ in }
}
