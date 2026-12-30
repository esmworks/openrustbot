import OrbKit
import SwiftUI

/// The models the server starts new bots on, falls back on and consults, and what a turn's context may cost. Each
/// choice is saved together with the others.
struct ModelDefaultsCard: View {
    let api: Api
    @State private var sources = ModelSources()
    @State private var newSource = ""
    @State private var newModel = ""
    @State private var fallbackSource = ""
    @State private var fallbackModel = ""
    @State private var advisorSource = ""
    @State private var advisorModel = ""
    @State private var claudeAdvisor = ""
    @State private var cache = "5m"
    @State private var contextLimit = "0"

    /// The Claude models the server lets bots consult; the server holds the same list.
    static let claudeChoices: [(value: String, title: String)] = [
        ("", String(localized: "Off")), ("fable", "Fable"), ("opus", "Opus"), ("sonnet", "Sonnet"),
    ]

    /// How long bots keep their prompt cache.
    static let cacheChoices: [(value: String, title: String)] = [
        ("5m", String(localized: "5 minutes")), ("1h", String(localized: "1 hour")),
    ]

    /// The context limits offered, in tokens; "0" is the server's default, 200K.
    static let limitChoices: [(value: String, title: String)] = [
        ("0", "200K"), ("100000", "100K"), ("300000", "300K"), ("400000", "400K"), ("500000", "500K"),
        ("750000", "750K"), ("1000000", "1M"),
    ]

    /// Anthropic's own models are Claude bots' already.
    var providers: [ModelSource] { sources.providers.filter { $0.id != "anthropic" } }

    var body: some View {
        ServerSettingsCard(api: api, fill: fill, change: change) {
            PageSection(title: String(localized: "New bots"),
                        footer: String(localized: "The AI a bot made without one of its own starts on. Bots that exist keep theirs; each bot's model can still be changed on its own.")) {
                ModelSourceRows(api: api, label: String(localized: "Connection"), none: String(localized: "Server's default"),
                                sources: sources.agents + providers, source: $newSource, model: $newModel)
            }
            PageSection(title: String(localized: "Fallback model"),
                        footer: String(localized: "When a bot's account or model cannot answer (a usage limit, an outage), that one turn runs on this model instead of waiting, with the bot owner's key for the provider. Off, the turn waits.")) {
                ModelSourceRows(api: api, label: String(localized: "Provider"), none: String(localized: "Off"),
                                sources: providers, source: $fallbackSource, model: $fallbackModel)
            }
            PageSection(title: String(localized: "Advisor model (Claude bots)"),
                        footer: String(localized: "A Claude bot on another model family can consult this model while it works. It is billed at its own rates.")) {
                SettingsChoiceRow(label: String(localized: "Model"), choices: Self.claudeChoices + extra(claudeAdvisor, Self.claudeChoices), value: $claudeAdvisor)
            }
            PageSection(title: String(localized: "Advisor model (other providers)"),
                        footer: String(localized: "Bots on other providers get a tool that asks this model when they are stuck, at most three times a turn, with the bot owner's key. Its tokens are billed at its own rates.")) {
                ModelSourceRows(api: api, label: String(localized: "Provider"), none: String(localized: "Off"),
                                sources: providers, source: $advisorSource, model: $advisorModel)
            }
            PageSection(
                title: String(localized: "Costs"),
                footer: String(localized: "Every call pays for the whole context, so a smaller limit makes each turn cheaper. An hour of cache costs twice the input price to write instead of a quarter more, and pays when people write again after a pause of five minutes to an hour; a routine with nothing due soon keeps five minutes either way.")
            ) {
                SettingsChoiceRow(label: String(localized: "Prompt cache"), hint: String(localized: "For bots on an Anthropic API key."),
                                  choices: Self.cacheChoices, value: $cache)
                RowDivider()
                SettingsChoiceRow(label: String(localized: "Context limit"), hint: String(localized: "A chat is summarised once its context reaches this size."),
                                  choices: Self.limitChoices + (Self.limitChoices.contains { $0.value == contextLimit } ? [] : [(contextLimit, "\((UInt64(contextLimit) ?? 0) / 1000)K")]),
                                  value: $contextLimit)
            }
        }
        .task { if let found = try? await ModelSources.load(api) { sources = found } }
    }

    func fill(_ s: ServerSettings) {
        (newSource, newModel) = (s.newBotEngine ?? "").isEmpty ? ("", "") : ModelSource.of(engine: s.newBotEngine, model: s.newBotModel)
        (fallbackSource, fallbackModel) = ModelSource.split(s.fallbackModel ?? "")
        (advisorSource, advisorModel) = ModelSource.split(s.codezalAdvisorModel ?? "")
        claudeAdvisor = s.claudeAdvisorModel ?? ""
        cache = s.promptCacheHour == true ? "1h" : "5m"
        contextLimit = String(s.contextLimitTokens ?? 0)
    }

    func change() -> Result<EditServerSettings, SettingsInputError> {
        // A provider picked without its model would be saved as none, which the person did not ask for.
        let provided = !sources.agents.contains { $0.id == newSource }
        if [(newSource, newModel, provided), (fallbackSource, fallbackModel, true), (advisorSource, advisorModel, true)]
            .contains(where: { !$0.0.isEmpty && $0.1.typed.isEmpty && $0.2 }) {
            return .failure(SettingsInputError(words: String(localized: "Pick a model")))
        }
        func written(_ source: String, _ model: String) -> String { source.isEmpty ? "" : "\(source)/\(model.typed)" }
        return .success(EditServerSettings(
            fallbackModel: written(fallbackSource, fallbackModel),
            claudeAdvisorModel: claudeAdvisor,
            codezalAdvisorModel: written(advisorSource, advisorModel),
            newBotEngine: newSource.isEmpty ? "" : provided ? "codezal" : newSource,
            newBotModel: newSource.isEmpty ? "" : provided ? written(newSource, newModel) : newModel,
            promptCacheHour: cache == "1h",
            contextLimitTokens: UInt64(contextLimit) ?? 0
        ))
    }

    /// A value the server holds that is not in the list, so the menu still shows it.
    func extra(_ value: String, _ list: [(value: String, title: String)]) -> [(value: String, title: String)] {
        list.contains { $0.value == value } ? [] : [(value, value)]
    }
}
