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
struct SettingsInputError: LocalizedError {
    let words: String
    var errorDescription: String? { words }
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

// MARK: Memory

/// How the person's bots keep notes: how often a bot goes over a chat to update its notes, and whether quiet chats are looked over for what the person still has to see to.
/// These are the person's own; any person may change them.
struct MemorySettingsSection: View {
    let api: Api
    @State private var loaded: MemorySettings?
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
                    // A server with levels has these beside them, in General.
                    if loaded.proactivity == nil { ReminderSettings(loaded: loaded, save: save) }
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
            saved = .done
        } catch {
            saved = .failed(error.localizedDescription)
        }
    }
}

// MARK: Voices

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
