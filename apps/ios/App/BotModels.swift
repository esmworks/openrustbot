import OrbKit
import SwiftUI

/// Every bot of the person's with the model it runs on, each changed from here, or all of them at once.
struct BotModelsSection: View {
    let api: Api
    let bots: [Bot]
    @State private var sources: ModelSources?
    @State private var changed: [String: Bot] = [:]
    @State private var open: Open?
    @State private var said: String?
    @State private var all = false

    /// The first bots shown before the rest are asked for.
    static let first = 6

    enum Open: Identifiable {
        case one(Bot), all
        var id: String { if case .one(let bot) = self { bot.id } else { "" } }
    }

    var body: some View {
        if !bots.isEmpty {
            VStack(alignment: .leading, spacing: 6) {
                PageSection(title: String(localized: "Your bots' models"),
                            footer: String(localized: "Each bot's connection, model and effort. A change is saved at once, for all the bot's chats.")) {
                    if bots.count > 1 {
                        PageRow(label: String(localized: "All bots"), symbol: .bot) { open = .all }
                        RowDivider()
                    }
                    ForEach(Array((all ? now : Array(now.prefix(Self.first))).enumerated()), id: \.element.id) { i, bot in
                        if i > 0 { RowDivider() }
                        PageRow(label: bot.name, detail: words(bot)) { open = .one(bot) }
                    }
                    if !all, bots.count > Self.first {
                        RowDivider()
                        PageRow(label: String(localized: "Show all (\(bots.count))"), symbol: .chevronDown) { all = true }
                    }
                }
                if let said { SettingsNote(text: said) }
            }
            .task { sources = try? await ModelSources.load(api) }
            .sheet(item: $open) { which in
                switch which {
                case .one(let bot):
                    BotModelForm(api: api, title: bot.name, bots: [bot], sources: sources?.all ?? [], saved: took)
                case .all:
                    BotModelForm(api: api, title: String(localized: "All bots"), bots: now, sources: sources?.all ?? [], saved: took)
                }
            }
        }
    }

    /// The bots as last changed here; the list itself catches up a moment later.
    var now: [Bot] { bots.map { changed[$0.id] ?? $0 } }

    func words(_ bot: Bot) -> String {
        let (source, model) = ModelSource.of(engine: bot.engine, model: bot.model)
        let name = sources?.all.first { $0.id == source }?.name ?? (source == "claude" ? "Claude" : source == "codex" ? "Codex" : source)
        let effort = bot.effort.flatMap { $0.isEmpty ? nil : ModelPicker.name(of: $0) }
        return [name, model.isEmpty ? String(localized: "Default") : model, effort].compactMap { $0 }.joined(separator: " · ")
    }

    func took(_ bots: [Bot], _ words: String?) {
        for bot in bots { changed[bot.id] = bot }
        said = words
    }
}

/// The connection, model and effort given to one bot or to several.
private struct BotModelForm: View {
    let api: Api
    let title: String
    let bots: [Bot]
    let sources: [ModelSource]
    let saved: ([Bot], String?) -> Void
    @State private var source: String
    @State private var model: String
    @State private var effort: String

    init(api: Api, title: String, bots: [Bot], sources: [ModelSource], saved: @escaping ([Bot], String?) -> Void) {
        self.api = api
        self.title = title
        self.bots = bots
        self.sources = sources
        self.saved = saved
        let one = bots.count == 1 ? bots.first : nil
        let now = ModelSource.of(engine: one?.engine, model: one?.model)
        _source = State(initialValue: now.source)
        _model = State(initialValue: now.model)
        _effort = State(initialValue: one?.effort ?? "")
    }

    var picked: ModelSource? { sources.first { $0.id == source } }

    var changes: [(Bot, UpdateBot)] {
        guard let picked else { return [] }
        return bots.compactMap { bot in modelChange(of: bot, source: picked, model: model.typed, effort: effort).map { (bot, $0) } }
    }

    var body: some View {
        VaultForm(title: title, save: bots.count > 1 ? String(localized: "Give to all") : String(localized: "Save"),
                  ready: picked.map { !$0.provider || !model.typed.isEmpty } == true) {
            // One after another: those already changed stay so when a later one is refused.
            var done: [Bot] = []
            do {
                for (bot, change) in changes { done.append(try await api.updateBot(bot.id, change)) }
            } catch {
                saved(done, nil)
                throw error
            }
            saved(done, bots.count == 1 ? nil : done.isEmpty ? String(localized: "All your bots have it already.") : String(localized: "\(done.count) bots changed."))
        } fields: {
            PageSection(footer: bots.count > 1 ? given : nil) {
                ModelSourceRows(api: api, label: String(localized: "Connection"), sources: sources, source: $source, model: $model, effort: $effort)
            }
        }
    }

    var given: String {
        let names = changes.map(\.0.name).formatted(.list(type: .and))
        if names.isEmpty { return String(localized: "All your bots have it already.") }
        return changes.contains { $0.1.engine != nil }
            ? String(localized: "The choice is given to: \(names). Those that move to another connection start their chats' sessions anew; the messages stay.")
            : String(localized: "The choice is given to: \(names).")
    }
}
