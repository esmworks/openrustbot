import AppIntents
import OrbKit

/// A bot of the open server, as Shortcuts, Siri and the controls know it. The app keeps the list for its extensions, so
/// it is there without asking the server.
struct BotEntity: AppEntity {
    static let typeDisplayRepresentation: TypeDisplayRepresentation = "Bot"
    static let defaultQuery = BotQuery()

    var id: String
    var name: String

    var displayRepresentation: DisplayRepresentation { DisplayRepresentation(title: "\(name)") }

    static func all() -> [BotEntity] {
        (ShareDirectory.load()?.bots ?? []).map { BotEntity(id: $0.id, name: $0.name) }
    }

    /// The chat the bot's words go to: the one with its latest.
    var chat: String? { ShareDirectory.load()?.bots.first { $0.id == id }?.chat }
}

struct BotQuery: EntityStringQuery {
    func entities(for ids: [String]) async throws -> [BotEntity] { BotEntity.all().filter { ids.contains($0.id) } }

    func entities(matching text: String) async throws -> [BotEntity] {
        BotEntity.all().filter { $0.name.localizedCaseInsensitiveContains(text) }
    }

    func suggestedEntities() async throws -> [BotEntity] { BotEntity.all() }
}

/// Opens a bot's chat; with none chosen, the one with the latest words. Built into the app, where it runs, and into the
/// widgets, whose control names it.
struct OpenBot: AppIntent {
    static let title: LocalizedStringResource = "Open a bot's chat"
    static let description = IntentDescription("Opens the chat with a bot, or the latest one.")
    static let openAppWhenRun = true

    @Parameter(title: "Bot") var bot: BotEntity?

    init() {}

    @MainActor func perform() async throws -> some IntentResult {
        // A notice that came while the app was away moved its bot up in the glance, not in the list of the bots.
        let latest = Glance.load()?.bots.first?.chat ?? BotEntity.all().first?.chat
        if let chat = bot?.chat ?? latest { Opening.open(chat) }
        return .result()
    }
}
