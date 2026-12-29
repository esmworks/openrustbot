import OrbKit
import SwiftUI
import UIKit

// The cards of the settings sections that read and change the server's own settings and the person's memory and
// voice settings, and the rows they are made of. Anyone may read the server's settings; only its owner and admins may
// change them, so those cards show only to them, as the desktop's do.

/// A line under a card: what the save did, in red when the server refused or failed.
struct SettingsNote: View {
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
struct SettingsFieldRow: View {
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
struct SettingsChoiceRow: View {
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
enum Saved: Equatable {
    case nothing
    case done
    case failed(String)
}

struct SaveButton: View {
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

// MARK: Server settings

/// The server's settings as one card shows and saves a part of them: it reads them all, and a save sends only the
/// card's own fields, so a card on one page never writes back what another page changed meanwhile.
struct ServerSettingsCard<Fields: View>: View {
    let api: Api
    /// Fills the card's fields from what the server holds.
    let fill: (ServerSettings) -> Void
    /// The change the card's save sends, or the words saying why what was typed cannot be sent.
    let change: () -> Result<EditServerSettings, SettingsInputError>
    @ViewBuilder let fields: Fields
    @State private var loaded = false
    @State private var problem: String?
    @State private var busy = false
    @State private var saved = Saved.nothing

    var body: some View {
        Group {
            if loaded {
                VStack(alignment: .leading, spacing: 20) {
                    fields
                    SaveButton(busy: busy) { Task { await save() } }
                    switch saved {
                    case .nothing: EmptyView()
                    case .done: SettingsNote(text: String(localized: "Saved."))
                    case .failed(let why): SettingsNote(text: why, failed: true)
                    }
                }
            } else if let problem {
                SettingsNote(text: problem, failed: true)
            } else {
                ProgressView().frame(maxWidth: .infinity, minHeight: 52)
            }
        }
        .task {
            do {
                fill(try await api.serverSettings())
                loaded = true
            } catch {
                problem = error.localizedDescription
            }
        }
    }

    func save() async {
        let edit: EditServerSettings
        switch change() {
        case .success(let e): edit = e
        case .failure(let why):
            saved = .failed(why.words)
            return
        }
        busy = true
        saved = .nothing
        defer { busy = false }
        do {
            fill(try await api.editServerSettings(edit))
            saved = .done
        } catch {
            // A refusal (403) is the server's own words: only the owner and admins change these. What was typed stays.
            saved = .failed(error.localizedDescription)
        }
    }
}

/// What was typed that cannot be sent, in words for the person.
struct SettingsInputError: Error {
    let words: String
}

/// The clock the server counts days, months and routines' times in.
struct TimeZoneCard: View {
    let api: Api
    @State private var zone = ""

    var body: some View {
        ServerSettingsCard(api: api, fill: { zone = $0.timezone }, change: {
            .success(EditServerSettings(timezone: zone.trimmingCharacters(in: .whitespaces)))
        }) {
            PageSection(
                title: String(localized: "Clock"),
                footer: String(localized: "The month and the day of the spending limits, and the times routines run at, follow this time zone.")
            ) {
                SettingsFieldRow(label: String(localized: "Time zone (e.g. Europe/Istanbul)"), text: $zone, placeholder: TimeZone.current.identifier)
            }
        }
    }
}

/// How much the server may spend in a day and a month.
struct SpendingLimitCard: View {
    let api: Api
    @State private var daily = ""
    @State private var monthly = ""

    var body: some View {
        ServerSettingsCard(api: api, fill: { s in
            daily = Self.written(s.dailyLimitUsd)
            monthly = Self.written(s.monthlyLimitUsd)
        }, change: {
            guard let d = Self.limit(daily) else { return .failure(SettingsInputError(words: String(localized: "\"\(daily)\" is not an amount."))) }
            guard let m = Self.limit(monthly) else { return .failure(SettingsInputError(words: String(localized: "\"\(monthly)\" is not an amount."))) }
            return .success(EditServerSettings(dailyLimitUsd: d, monthlyLimitUsd: m))
        }) {
            PageSection(
                title: String(localized: "Spending limit"),
                footer: String(localized: "When the limit is reached, no new work starts; work in progress finishes. The month and the day begin at midnight in the server's time zone. Empty or 0 means no limit.")
            ) {
                SettingsFieldRow(label: String(localized: "Daily limit ($)"), text: $daily, keyboard: .decimalPad)
                RowDivider()
                SettingsFieldRow(label: String(localized: "Monthly limit ($)"), text: $monthly, keyboard: .decimalPad)
            }
        }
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
}

/// The models the server falls back on and consults, and what a turn's context may cost.
struct ModelDefaultsCard: View {
    let api: Api
    @State private var fallback = ""
    @State private var claudeAdvisor = ""
    @State private var codezalAdvisor = ""
    @State private var cache = "5m"
    @State private var contextLimit = "0"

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
        ("0", "200K"), ("100000", "100K"), ("300000", "300K"), ("400000", "400K"), ("500000", "500K"),
        ("750000", "750K"), ("1000000", "1M"),
    ]

    var body: some View {
        ServerSettingsCard(api: api, fill: { s in
            fallback = s.fallbackModel ?? ""
            claudeAdvisor = s.claudeAdvisorModel ?? ""
            codezalAdvisor = s.codezalAdvisorModel ?? ""
            cache = s.promptCacheHour == true ? "1h" : "5m"
            contextLimit = String(s.contextLimitTokens ?? 0)
        }, change: {
            .success(EditServerSettings(
                fallbackModel: fallback.trimmingCharacters(in: .whitespaces),
                claudeAdvisorModel: claudeAdvisor,
                codezalAdvisorModel: codezalAdvisor.trimmingCharacters(in: .whitespaces),
                promptCacheHour: cache == "1h",
                contextLimitTokens: UInt64(contextLimit) ?? 0
            ))
        }) {
            PageSection(title: String(localized: "Models")) {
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
}

// MARK: Memory

/// How the person's bots keep notes: the embeddings model that finds a note by what it means, how often a bot goes
/// over a chat to update its notes, and whether quiet chats are looked over for what the person still has to see to.
/// These are the person's own; any person may change them.
struct MemorySettingsSection: View {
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
        // A stack rather than a group, so the load has a view to start from before anything is shown.
        VStack(alignment: .leading, spacing: 20) {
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
                    PageSection(
                        title: String(localized: "To follow up"),
                        footer: String(localized: "A minute after a chat goes quiet, a small model reads its latest messages and puts deadlines, replies you owe, next steps and ideas on Today. A deadline is brought up in that chat before it is due. At most 12 looks a day at your chats, the rest the next day; what looks like a key or token is masked.")
                    ) {
                        ToggleRow(
                            label: String(localized: "Notice what to follow up"),
                            isOn: Binding(
                                get: { loaded.looseEnds ?? true },
                                set: { on in Task { await save(EditMemorySettings(looseEnds: on)) } }
                            )
                        )
                    }
                    if let from = loaded.remindFrom, let until = loaded.remindUntil, 0 <= from, from < until, until < 24 {
                        PageSection(
                            title: String(localized: "Reminder hours"),
                            footer: String(localized: "The hours of your day in which a deadline or a promise is brought up, in the time zone of the app you used last.")
                        ) {
                            hourRow(String(localized: "Remind me from"), 0..<until, from) { EditMemorySettings(remindFrom: $0, timezone: TimeZone.current.identifier) }
                            RowDivider()
                            hourRow(String(localized: "Remind me until"), (from + 1)..<24, until) { EditMemorySettings(remindUntil: $0, timezone: TimeZone.current.identifier) }
                        }
                    }
                    switch saved {
                    case .nothing: EmptyView()
                    case .done: SettingsNote(text: String(localized: "Saved."))
                    case .failed(let why): SettingsNote(text: why, failed: true)
                    }
                }
            } else if let problem {
                SettingsNote(text: problem, failed: true)
            } else {
                ProgressView().frame(maxWidth: .infinity, minHeight: 52)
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

    /// One end of the hours the person is reminded in, offered only on its side of the other.
    func hourRow(_ label: String, _ hours: Range<Int64>, _ now: Int64, _ change: @escaping (Int64) -> EditMemorySettings) -> some View {
        SettingsChoiceRow(
            label: label,
            choices: hours.map { (value: String($0), title: String(format: "%02d:00", Int($0))) },
            value: Binding(
                get: { String(now) },
                set: { chosen in
                    if let hour = Int64(chosen), hour != now { Task { await save(change(hour)) } }
                }
            )
        )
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
struct VoiceSettingsSection: View {
    let api: Api
    @State private var loaded = false
    @State private var transcription = ""
    @State private var live = ""
    @State private var liveVoice = ""
    /// The live voice is being written rather than picked from the list.
    @State private var writesOwnVoice = false
    @State private var problem: String?
    @State private var busy = false
    @State private var saved = Saved.nothing

    var body: some View {
        // A stack rather than a group, so the load has a view to start from before anything is shown.
        VStack(alignment: .leading, spacing: 20) {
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
                        // OpenAI's live voices are picked from a list, as its console offers them; others are written by name.
                        if live.trimmingCharacters(in: .whitespaces).lowercased().hasPrefix("openai/") {
                            SettingsChoiceRow(label: String(localized: "Voice"), choices: LiveVoices.choices(), value: liveVoiceChoice)
                            if LiveVoices.writesOwn(writesOwnVoice, liveVoice) {
                                SettingsFieldRow(
                                    label: String(localized: "Voice name"),
                                    text: $liveVoice,
                                    placeholder: String(localized: "e.g. marin"),
                                    hint: String(localized: "For a voice OpenAI added that the list doesn't have yet: its name as OpenAI's console shows it.")
                                )
                            }
                        } else {
                            SettingsFieldRow(label: String(localized: "Voice"), text: $liveVoice, placeholder: String(localized: "Kore, marin, or empty"))
                        }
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
            } else {
                ProgressView().frame(maxWidth: .infinity, minHeight: 52)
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

    /// The list's choice for the voice written: a listed voice, OpenAI's own when none, or writing another.
    private var liveVoiceChoice: Binding<String> {
        Binding(
            get: { LiveVoices.writesOwn(writesOwnVoice, liveVoice) ? LiveVoices.other : (LiveVoices.listed(liveVoice)?.id ?? "") },
            set: { chosen in
                if chosen == LiveVoices.other {
                    // The field starts empty rather than with a listed name, which would read as that voice chosen.
                    if LiveVoices.listed(liveVoice) != nil { liveVoice = "" }
                    writesOwnVoice = true
                } else {
                    liveVoice = chosen
                    writesOwnVoice = false
                }
            }
        )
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

/// The voices OpenAI's GPT-Live speaks in, as its console lists them, so a person picks one by its name and language
/// instead of having to know how OpenAI spells it. OpenAI adds voices from time to time, so the list also has a way to
/// write any other name.
enum LiveVoices {
    struct Voice {
        let id: String
        let name: String
        /// The language whose speakers want this voice first.
        let language: String
        /// The language as its speakers write it, with the accent when one language has several.
        let group: String
        let female: Bool
    }

    /// The choice for writing a voice the list does not have; not a voice id, so it can't clash with one.
    static let other = "-other"

    static let all: [Voice] = [
        Voice(id: "orkun", name: "Orkun", language: "tr", group: "Türkçe", female: false),
        Voice(id: "yaz", name: "Yaz", language: "tr", group: "Türkçe", female: true),
        Voice(id: "marin", name: "Marin", language: "en", group: "English (US)", female: true),
        Voice(id: "cedar", name: "Cedar", language: "en", group: "English (US)", female: false),
        Voice(id: "gleam", name: "Gleam", language: "en", group: "English (US)", female: true),
        Voice(id: "meridian", name: "Meridian", language: "en", group: "English (US)", female: false),
        Voice(id: "delta", name: "Delta", language: "en", group: "English (US South)", female: true),
        Voice(id: "cinder", name: "Cinder", language: "en", group: "English (US South)", female: false),
        Voice(id: "halo", name: "Halo", language: "en", group: "English (UK)", female: true),
        Voice(id: "vesper", name: "Vesper", language: "en", group: "English (UK)", female: false),
        Voice(id: "pearl", name: "Pearl", language: "en", group: "English (AU)", female: true),
        Voice(id: "quartz", name: "Quartz", language: "en", group: "English (AU)", female: true),
        Voice(id: "ripple", name: "Ripple", language: "en", group: "English (AU)", female: false),
        Voice(id: "willow", name: "Willow", language: "en", group: "English (IE)", female: true),
        Voice(id: "stone", name: "Stone", language: "en", group: "English (IE)", female: false),
        Voice(id: "beacon", name: "Beacon", language: "en", group: "English (PH)", female: false),
        Voice(id: "calandria", name: "Calandria", language: "es", group: "Español (AR)", female: true),
        Voice(id: "compas", name: "Compás", language: "es", group: "Español (AR)", female: false),
        Voice(id: "hornero", name: "Hornero", language: "es", group: "Español (AR)", female: false),
        Voice(id: "luciernaga", name: "Luciérnaga", language: "es", group: "Español (MX)", female: true),
        Voice(id: "destello", name: "Destello", language: "es", group: "Español (MX)", female: false),
        Voice(id: "bossa", name: "Bossa", language: "pt", group: "Português (BR)", female: true),
        Voice(id: "tempo", name: "Tempo", language: "pt", group: "Português (BR)", female: false),
        Voice(id: "nuri", name: "Nuri", language: "de", group: "Deutsch", female: true),
        Voice(id: "juni", name: "Juni", language: "de", group: "Deutsch", female: true),
        Voice(id: "flitz", name: "Flitz", language: "de", group: "Deutsch", female: false),
        Voice(id: "brise", name: "Brise", language: "fr", group: "Français", female: true),
        Voice(id: "sillage", name: "Sillage", language: "fr", group: "Français", female: false),
        Voice(id: "nira", name: "Nira", language: "hi", group: "हिन्दी", female: true),
        Voice(id: "harema", name: "Harema", language: "ja", group: "日本語", female: true),
        Voice(id: "shida", name: "Shida", language: "ja", group: "日本語", female: false),
        Voice(id: "noeul", name: "Noeul", language: "ko", group: "한국어", female: true),
        Voice(id: "tanyang", name: "Tanyang", language: "zh", group: "中文", female: false),
    ]

    /// The listed voice `voice` names, spelled in any case.
    static func listed(_ voice: String) -> Voice? {
        let voice = voice.trimmingCharacters(in: .whitespaces).lowercased()
        return all.first { $0.id == voice }
    }

    /// Whether a field to write the voice in shows: the person chose to, or a voice is saved the list lacks.
    static func writesOwn(_ own: Bool, _ voice: String) -> Bool {
        own || (!voice.trimmingCharacters(in: .whitespaces).isEmpty && listed(voice) == nil)
    }

    /// The menu's choices: OpenAI's own voice, writing another, then the voices, those of the phone's language first.
    static func choices() -> [(value: String, title: String)] {
        let language = Locale.current.language.languageCode?.identifier ?? ""
        let voices = all.filter { $0.language == language } + all.filter { $0.language != language }
        return [("", String(localized: "OpenAI's own voice")), (other, String(localized: "Write another voice…"))]
            + voices.map { v in (v.id, "\(v.name) · \(v.group) · \(v.female ? String(localized: "Female") : String(localized: "Male"))") }
    }
}
