import Foundation

/// What a store keeps on this phone between starts, so the bots and chats show at once and can be read without a
/// network. The feed then asks only for what changed since `lastRev`; the server's log brings deletions as events too,
/// so nothing removed meanwhile stays.
public struct StoreSnapshot: Codable, Sendable {
    /// Changed when the snapshot's shape changes, so an older one is dropped rather than misread.
    public static let version = 1
    public var version: Int
    public var lastRev: UInt64
    public var me: Person?
    public var people: [PersonInfo]
    public var bots: [Bot]
    public var groups: [Group]
    public var chats: [Chat]
    public var routines: [Routine]
    public var places: [BotPlace]
    public var tasks: [BoardTask]
    public var cards: [Card]
    public var messages: [String: [ChatMessage]]
    /// What was written and not sent, by chat; absent in a snapshot from before drafts were kept.
    public var drafts: [String: String]?
    /// What was filled in on waiting cards and not sent, by card; absent in a snapshot from before this was kept.
    public var cardAnswers: [String: CardAnswers]?
    /// When each chat left with something unread was last read; absent in a snapshot from before this was kept.
    public var reads: [String: Int64]?
}

extension ChatStore {
    /// Everything saved so far; nil before the feed has brought anything, as there is nothing to keep then.
    public func snapshot(me: Person?, people: [PersonInfo]) -> StoreSnapshot? {
        guard let lastRev, caughtUp else { return nil }
        return StoreSnapshot(version: StoreSnapshot.version, lastRev: lastRev, me: me, people: people, bots: bots,
                             groups: groups, chats: chats, routines: routines, places: Array(places.values),
                             tasks: tasks, cards: Array(cards.values), messages: savedMessages, drafts: keptDrafts, cardAnswers: cardAnswers, reads: keptReads)
    }
}

/// The snapshots on disk, one file for each server in the app's caches, where only this app reads them.
public enum StoreCache {
    static var folder: URL {
        FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0].appending(path: "chats", directoryHint: .isDirectory)
    }

    static func file(_ server: String) -> URL {
        // The server's id is made by this app (a UUID), safe as a file name.
        folder.appending(path: "\(server).json")
    }

    public static func load(server: String) -> StoreSnapshot? {
        guard let data = try? Data(contentsOf: file(server)),
              let snapshot = try? JSONDecoder().decode(StoreSnapshot.self, from: data),
              snapshot.version == StoreSnapshot.version else { return nil }
        return snapshot
    }

    /// Writes one after another, off the main thread: encoding every chat's messages takes long enough to be felt on
    /// the screen, and an older snapshot must never land after a newer one.
    private static let writer = DispatchQueue(label: "chats-cache", qos: .utility)

    /// `save`, on the writer queue; `done` runs once the file is written (or could not be).
    public static func saveInBackground(_ snapshot: StoreSnapshot, server: String, done: @escaping @Sendable () -> Void) {
        writer.async {
            save(snapshot, server: server)
            done()
        }
    }

    public static func save(_ snapshot: StoreSnapshot, server: String) {
        do {
            try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
            let data = try JSONEncoder().encode(snapshot)
            // Kept from other apps and readable only while the phone is unlocked once, like the key to the server.
            try data.write(to: file(server), options: [.atomic, .completeFileProtectionUntilFirstUserAuthentication])
        } catch {
            // A cache that cannot be written only costs the next start its head start.
        }
    }

    /// A server left for good, or signed out of: what it said stays on this phone no longer.
    public static func forget(server: String) {
        // After any write still waiting, so that write does not bring the file back.
        writer.sync { _ = try? FileManager.default.removeItem(at: file(server)) }
    }
}
