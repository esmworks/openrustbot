import OrbKit
import SwiftUI
import UIKit

/// The server's own settings (spending limits, time zone, the fallback and advisor models), and below them the
/// person's own memory and voice settings. Anyone may read the server's; only its owner and admins may change them,
/// and the server's refusal is shown where the change was tried while the page stays as it was.
struct ServerSettingsView: View {
    let api: Api

    var body: some View {
        Page(title: String(localized: "Server settings")) {
            ServerLimitsSection(api: api)
            MemorySettingsSection(api: api)
            VoiceSettingsSection(api: api)
        }
    }
}

/// A line under a card: what the save did, in red when the server refused or failed.
private struct SettingsNote: View {
    let text: String
    var failed = false

    var body: some View {
        Text(text)
            .font(.system(size: 15))
            .foregroundStyle(failed ? Palette.destructive : Palette.mutedText)
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.horizontal, 16)
    }
}

/// A labelled field in a card: the label over the text, a hint under it.
private struct SettingsFieldRow: View {
    let label: String
    @Binding var text: String
    var placeholder = ""
    var hint: String?
    var keyboard: UIKeyboardType = .default

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            Text(label).font(.system(size: 15, weight: .medium)).foregroundStyle(Palette.mutedText)
            TextField(placeholder, text: $text)
                .font(.system(size: 17))
                .foregroundStyle(Palette.foreground)
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled()
                .keyboardType(keyboard)
            if let hint {
                Text(hint).font(.system(size: 14)).foregroundStyle(Palette.mutedText)
            }
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 10)
        .frame(maxWidth: .infinity, alignment: .leading)
    }
}

/// A row with a menu of choices, showing the chosen one on the right.
private struct SettingsChoiceRow: View {
    let label: String
    var hint: String?
    let choices: [(value: String, title: String)]
    @Binding var value: String

    var body: some View {
        VStack(alignment: .leading, spacing: 4) {
            HStack {
                Text(label).font(.system(size: 17)).foregroundStyle(Palette.foreground)
                Spacer(minLength: 8)
                Picker(label, selection: $value) {
                    ForEach(Array(choices.enumerated()), id: \.offset) { Text($0.element.title).tag($0.element.value) }
                }
                .labelsHidden()
                .tint(Palette.mutedText)
            }
            if let hint {
                Text(hint).font(.system(size: 14)).foregroundStyle(Palette.mutedText)
            }
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 10)
        .frame(minHeight: 52)
    }
}

/// What the save of a section did.
private enum Saved: Equatable {
    case nothing
    case done
    case failed(String)
}

private struct SaveButton: View {
    let busy: Bool
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            if busy { ProgressView().tint(Palette.onPrimary) } else { Text("Save") }
        }
        .buttonStyle(PrimaryButton())
        .disabled(busy)
    }
}

// MARK: Limits, time zone, models

private struct ServerLimitsSection: View {
    let api: Api
    @State private var loaded: ServerSettings?
    @State private var problem: String?
    @State private var daily = ""
    @State private var monthly = ""
    @State private var zone = ""
    @State private var fallback = ""
    @State private var claudeAdvisor = ""
    @State private var codezalAdvisor = ""
    @State private var cache = "5m"
    @State private var contextLimit = "0"
    @State private var busy = false
    @State private var saved = Saved.nothing

    /// The Claude models the server lets bots consult; the server holds the same list.
    static let claudeChoices: [(value: String, title: String)] = [
        ("", String(localized: "None")), ("fable", "Fable"), ("opus", "Opus"), ("sonnet", "Sonnet"),
    ]

    /// How long bots keep their prompt cache.
    static let cacheChoices: [(value: String, title: String)] = [
        ("5m", String(localized: "5 minutes")), ("1h", String(localized: "1 hour")),
    ]

    /// The context limits offered, in tokens; "0" is the server's default, 200K.
    static let limitChoices: [(value: String, title: String)] = [
        ("0", "200K"), ("100000", "100K"), ("400000", "400K"), ("1000000", "1M"),
    ]

    var body: some View {
        Group {
            content
        }
        .task { await load() }
    }

    @ViewBuilder var content: some View {
        if loaded == nil {
            if let problem { SettingsNote(text: problem, failed: true) } else { ProgressView().frame(maxWidth: .infinity, minHeight: 52) }
        } else {
            VStack(alignment: .leading, spacing: 20) {
                PageSection(
                    title: String(localized: "Spending limit"),
                    footer: String(localized: "When the limit is reached, no new work starts; work in progress finishes. The month and the day begin at midnight in the server's time zone. Empty or 0 means no limit.")
                ) {
                    SettingsFieldRow(label: String(localized: "Daily limit ($)"), text: $daily, keyboard: .decimalPad)
                    RowDivider()
                    SettingsFieldRow(label: String(localized: "Monthly limit ($)"), text: $monthly, keyboard: .decimalPad)
                    RowDivider()
                    SettingsFieldRow(label: String(localized: "Time zone (e.g. Europe/Istanbul)"), text: $zone, placeholder: TimeZone.current.identifier)
                }
                PageSection(
                    title: String(localized: "Models"),
                    footer: String(localized: "Only the server's owner and admins can change these settings; anyone else can read them.")
                ) {
                    SettingsFieldRow(
                        label: String(localized: "Fallback model"),
                        text: $fallback,
                        placeholder: "openai/gpt-5",
                        hint: String(localized: "provider/model, for example openai/gpt-5. When a bot's account or model cannot answer, that one turn runs on this model with the bot owner's key for the provider. Empty for none.")
                    )
                    RowDivider()
                    SettingsChoiceRow(
                        label: String(localized: "Claude advisor model"),
                        hint: String(localized: "A Claude bot on another model family can consult this model while it works; it is billed at its own rates."),
                        choices: Self.claudeChoices + extraChoice(claudeAdvisor),
                        value: $claudeAdvisor
                    )
                    RowDivider()
                    SettingsFieldRow(
                        label: String(localized: "Advisor model for codezal bots"),
                        text: $codezalAdvisor,
                        placeholder: "openai/gpt-5",
                        hint: String(localized: "provider/model, for example openai/gpt-5. A bot on the codezal engine gets an advisor tool that asks this model, with the bot owner's key for the provider; it is billed at its own rates. Empty for none.")
                    )
                }
                PageSection(
                    title: String(localized: "Costs"),
                    footer: String(localized: "Every call pays for the whole context, so a smaller limit makes each turn cheaper. An hour of cache costs twice the input price to write instead of a quarter more, and pays when people write again after a pause of five minutes to an hour; a routine with nothing due soon keeps five minutes either way.")
                ) {
                    SettingsChoiceRow(
                        label: String(localized: "Prompt cache"),
                        hint: String(localized: "For bots on an Anthropic API key."),
                        choices: Self.cacheChoices,
                        value: $cache
                    )
                    RowDivider()
                    SettingsChoiceRow(
                        label: String(localized: "Context limit"),
                        hint: String(localized: "A chat is summarised once its context reaches this size."),
                        choices: Self.limitChoices + extraLimit(contextLimit),
                        value: $contextLimit
                    )
                }
                SaveButton(busy: busy) { Task { await save() } }
                switch saved {
                case .nothing: EmptyView()
                case .done: SettingsNote(text: String(localized: "Saved."))
                case .failed(let why): SettingsNote(text: why, failed: true)
                }
            }
        }
    }

    /// A value the server holds that is not in the list, so the menu still shows it.
    func extraChoice(_ value: String) -> [(value: String, title: String)] {
        Self.claudeChoices.contains { $0.value == value } ? [] : [(value, value)]
    }

    /// A limit the server holds that is not in the list, so the menu still shows it.
    func extraLimit(_ value: String) -> [(value: String, title: String)] {
        Self.limitChoices.contains { $0.value == value } ? [] : [(value, "\((UInt64(value) ?? 0) / 1000)K")]
    }

    init(api: Api) {
        self.api = api
    }

    func fill(_ s: ServerSettings) {
        loaded = s
        daily = Self.written(s.dailyLimitUsd)
        monthly = Self.written(s.monthlyLimitUsd)
        zone = s.timezone
        fallback = s.fallbackModel ?? ""
        claudeAdvisor = s.claudeAdvisorModel ?? ""
        codezalAdvisor = s.codezalAdvisorModel ?? ""
        cache = s.promptCacheHour == true ? "1h" : "5m"
        contextLimit = String(s.contextLimitTokens ?? 0)
    }

    static func written(_ limit: Double?) -> String {
        guard let limit, limit > 0 else { return "" }
        return limit == limit.rounded() ? String(Int(limit)) : String(limit)
    }

    /// A limit as the server takes it: empty is 0, which removes it.
    static func limit(_ text: String) -> Double? {
        let t = text.trimmingCharacters(in: .whitespaces).replacingOccurrences(of: ",", with: ".")
        if t.isEmpty { return 0 }
        guard let v = Double(t), v.isFinite, v >= 0 else { return nil }
        return v
    }

    func save() async {
        guard let d = Self.limit(daily) else {
            saved = .failed(String(localized: "\"\(daily)\" is not an amount."))
            return
        }
        guard let m = Self.limit(monthly) else {
            saved = .failed(String(localized: "\"\(monthly)\" is not an amount."))
            return
        }
        busy = true
        saved = .nothing
        defer { busy = false }
        let change = EditServerSettings(
            timezone: zone.trimmingCharacters(in: .whitespaces),
            dailyLimitUsd: d,
            monthlyLimitUsd: m,
            fallbackModel: fallback.trimmingCharacters(in: .whitespaces),
            claudeAdvisorModel: claudeAdvisor,
            codezalAdvisorModel: codezalAdvisor.trimmingCharacters(in: .whitespaces),
            promptCacheHour: cache == "1h",
            contextLimitTokens: UInt64(contextLimit) ?? 0
        )
        do {
            fill(try await api.editServerSettings(change))
            saved = .done
        } catch {
            // A refusal (403) is the server's own words: only the owner and admins change these. What was typed stays.
            saved = .failed(error.localizedDescription)
        }
    }
}

extension ServerLimitsSection {
    func load() async {
        do {
            fill(try await api.serverSettings())
        } catch {
            problem = error.localizedDescription
        }
    }
}

// MARK: Memory

/// How the person's bots keep notes: the embeddings model that finds a note by what it means, and how often a bot
/// goes over a chat to update its notes. These are the person's own; any person may change them.
private struct MemorySettingsSection: View {
    let api: Api
    @State private var loaded: MemorySettings?
    @State private var embeddings = ""
    @State private var problem: String?
    @State private var busy = false
    @State private var saved = Saved.nothing

    /// How a bot's review of a chat may be spaced, in the person's turns; 0 is never. The server holds the same list.
    static let reviewChoices: [(value: String, title: String)] = [
        ("0", String(localized: "Off")), ("10", String(localized: "Every \(10) turns")),
        ("20", String(localized: "Every \(20) turns")), ("40", String(localized: "Every \(40) turns")),
    ]

    var body: some View {
        Group {
            if let loaded {
                VStack(alignment: .leading, spacing: 20) {
                    PageSection(
                        title: String(localized: "Search by meaning"),
                        footer: String(localized: "Lets a bot find notes that mean the same as its question without sharing a word. Write a provider and a model, like openai/text-embedding-3-small; your key for that provider is used. The text of your notes is sent to that provider. Empty is off.")
                    ) {
                        SettingsFieldRow(label: String(localized: "Embeddings model"), text: $embeddings, placeholder: String(localized: "provider/model, empty is off"))
                    }
                    SaveButton(busy: busy) { Task { await save(EditMemorySettings(embeddings: embeddings.trimmingCharacters(in: .whitespaces))) } }
                    PageSection(
                        title: String(localized: "Review"),
                        footer: String(localized: "After this many of your turns in a chat, the bot goes over what was said and updates the notes it wrote. Notes you wrote or pinned are never changed.")
                    ) {
                        SettingsChoiceRow(
                            label: String(localized: "Update notes from conversations"),
                            choices: Self.reviewChoices,
                            value: Binding(
                                get: { String(loaded.reviewEvery) },
                                set: { chosen in
                                    if let n = UInt32(chosen), n != loaded.reviewEvery { Task { await save(EditMemorySettings(reviewEvery: n)) } }
                                }
                            )
                        )
                    }
                    switch saved {
                    case .nothing: EmptyView()
                    case .done: SettingsNote(text: String(localized: "Saved."))
                    case .failed(let why): SettingsNote(text: why, failed: true)
                    }
                }
            } else if let problem {
                SettingsNote(text: problem, failed: true)
            }
        }
        .task {
            do {
                let m = try await api.memorySettings()
                loaded = m
                embeddings = m.embeddings
            } catch {
                problem = error.localizedDescription
            }
        }
    }

    /// Saves what changed; the server's words answer a model it cannot use.
    func save(_ change: EditMemorySettings) async {
        busy = true
        saved = .nothing
        defer { busy = false }
        do {
            let m = try await api.editMemorySettings(change)
            loaded = m
            embeddings = m.embeddings
            saved = .done
        } catch {
            saved = .failed(error.localizedDescription)
        }
    }
}

// MARK: Voice

/// The speech-to-text model that turns what the person dictates into words and reads their voice notes for the bot,
/// and the live voice their calls with bots speak with.
private struct VoiceSettingsSection: View {
    let api: Api
    @State private var loaded = false
    @State private var transcription = ""
    @State private var live = ""
    @State private var liveVoice = ""
    @State private var problem: String?
    @State private var busy = false
    @State private var saved = Saved.nothing

    var body: some View {
        Group {
            if loaded {
                VStack(alignment: .leading, spacing: 20) {
                    PageSection(
                        title: String(localized: "Voice"),
                        footer: String(localized: "Turns what you dictate into text, and reads voice notes for the bot. Write a provider and a model, like openai/gpt-4o-mini-transcribe, openai/whisper-1, or custom/<model> for any OpenAI-compatible service. The recording is sent to that provider with your key. Empty is off.")
                    ) {
                        SettingsFieldRow(label: String(localized: "Speech-to-text model"), text: $transcription, placeholder: String(localized: "provider/model, empty is off"))
                    }
                    PageSection(
                        title: String(localized: "Live voice for calls"),
                        footer: String(localized: "Call a bot from its chat and talk with it. This voice only listens and speaks: what you ask goes to the chat as your message, the bot does the work there, and the voice says its answer. Write gemini/gemini-4-live or openai/gpt-live-1.1. The call's audio goes to that provider with your key; nothing of the chat or the bot's notes does. Empty is off.")
                    ) {
                        SettingsFieldRow(label: String(localized: "Live voice model"), text: $live, placeholder: String(localized: "provider/model, empty is off"))
                        SettingsFieldRow(label: String(localized: "Voice"), text: $liveVoice, placeholder: String(localized: "Kore, marin, or empty"))
                    }
                    SaveButton(busy: busy) { Task { await save() } }
                    switch saved {
                    case .nothing: EmptyView()
                    case .done: SettingsNote(text: String(localized: "Saved."))
                    case .failed(let why): SettingsNote(text: why, failed: true)
                    }
                }
            } else if let problem {
                SettingsNote(text: problem, failed: true)
            }
        }
        .task {
            do {
                let v = try await api.voiceSettings()
                transcription = v.transcription
                live = v.live ?? ""
                liveVoice = v.liveVoice ?? ""
                loaded = true
            } catch {
                problem = error.localizedDescription
            }
        }
    }

    func save() async {
        busy = true
        saved = .nothing
        defer { busy = false }
        do {
            let v = try await api.editVoiceSettings(EditVoiceSettings(
                transcription: transcription.trimmingCharacters(in: .whitespaces),
                live: live.trimmingCharacters(in: .whitespaces),
                liveVoice: liveVoice.trimmingCharacters(in: .whitespaces)
            ))
            transcription = v.transcription
            live = v.live ?? ""
            liveVoice = v.liveVoice ?? ""
            saved = .done
        } catch {
            saved = .failed(error.localizedDescription)
        }
    }
}
