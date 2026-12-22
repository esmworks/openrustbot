import AppIntents
import OrbKit

/// Writes to a bot from Shortcuts, Siri or the Action button, without the app on screen, and gives the answer back when
/// it comes while the system still waits.
struct AskBot: AppIntent {
    static let title: LocalizedStringResource = "Ask a bot"
    static let description = IntentDescription("Sends your words to a bot and gives its answer.")
    /// The words go out as the person's own, so not from a locked phone.
    static let authenticationPolicy: IntentAuthenticationPolicy = .requiresAuthentication

    @Parameter(title: "Bot") var bot: BotEntity
    @Parameter(title: "Message", inputOptions: String.IntentInputOptions(multiline: true), requestValueDialog: "What do you want to say?")
    var words: String

    static var parameterSummary: some ParameterSummary { Summary("Ask \(\.$bot) \(\.$words)") }

    /// The system ends an intent that has not answered in half a minute; an answer later than this comes as a notice.
    static let longest = Duration.seconds(22)

    init() {}

    @MainActor func perform() async throws -> some IntentResult & ReturnsValue<String> & ProvidesDialog {
        // Behind the app's lock the chats are for the person alone, and nothing here can ask for their face.
        guard !Glance.locked else { throw AskProblem.locked }
        let list = ServerStore.load()
        guard let server = list.current else { throw AskProblem.noServer }
        guard ShareDirectory.load()?.server == server.id, let chat = bot.chat else { throw AskProblem.noChat }
        let api = Api(route: MainView.route(for: server))
        // Heard before it is sent: an answer that comes at once is not missed. A phone that kept nothing of the server
        // would be brought its whole past, so there the words are only sent.
        let store = ChatStore()
        let kept = StoreCache.load(server: server.id)
        if let kept { store.restore(kept) }
        let feed = kept.map { _ in Feed(route: api.route, store: store) }
        feed?.start()
        defer { feed?.stop() }
        let sent = try await api.send(chat: chat, nonce: UUID().uuidString.lowercased(), text: words)
        let end = ContinuousClock.now + Self.longest
        while feed != nil, ContinuousClock.now < end {
            if let answer = Self.answer(to: sent.message, in: store.messages(of: chat)) {
                return .result(value: answer.words, dialog: "\(answer.line)")
            }
            try await Task.sleep(for: .milliseconds(250))
        }
        return .result(value: "", dialog: "\(bot.name) is working on it. You will get a notification when it answers.")
    }

    /// The bot's first words after `asked`: as it wrote them, for the shortcut's next step, and on one line without
    /// Markdown's marks, to be shown or read aloud.
    static func answer(to asked: ChatMessage, in messages: [ChatMessage]) -> (words: String, line: String)? {
        guard let i = messages.firstIndex(where: { $0.id == asked.id }) else { return nil }
        for m in messages[(i + 1)...] {
            guard case .bot = m.author else { continue }
            let line = previewLine(m, me: nil)
            let words = plain(m.parts).trimmingCharacters(in: .whitespacesAndNewlines)
            if !line.isEmpty { return (words.isEmpty ? line : words, line) }
        }
        return nil
    }
}

enum AskProblem: Error, CustomLocalizedStringResourceConvertible {
    case locked, noServer, noChat

    var localizedStringResource: LocalizedStringResource {
        switch self {
        case .locked: "OpenRustBot is locked. Open the app to write to your bots."
        case .noServer: "This phone is not connected to a server. Open the app to connect it."
        case .noChat: "Open the app and write to this bot once first."
        }
    }
}

/// What Siri, Spotlight and the Action button offer without being set up in Shortcuts first.
struct BotShortcuts: AppShortcutsProvider {
    static var appShortcuts: [AppShortcut] {
        AppShortcut(
            intent: AskBot(),
            phrases: ["Ask \(.applicationName)", "Ask \(\.$bot) in \(.applicationName)"],
            shortTitle: "Ask a bot",
            systemImageName: "bubble.left.and.text.bubble.right"
        )
        AppShortcut(
            intent: OpenBot(),
            phrases: ["Open my latest \(.applicationName) chat"],
            shortTitle: "Open the chat",
            systemImageName: "bubble.left"
        )
    }
}
