import AVFoundation
import OrbKit
import SwiftUI

/// The voices the phone reads in. A voice is kept with the bot by its name, as the Mac app names it, so both read the
/// bot in one voice when they have it.
enum PhoneVoices {
    struct Voice: Identifiable, Equatable {
        let id: String
        /// What it is kept by: its name, with its language when several languages have a voice of that name.
        let name: String
        let language: String
    }

    static func all() -> [Voice] {
        let voices = AVSpeechSynthesisVoice.speechVoices()
        let shared = Dictionary(grouping: voices, by: \.name).filter { Set($0.value.map(\.language)).count > 1 }
        // A Mac writes the language of such a name in English, whatever the language of the Mac.
        let english = Locale(identifier: "en_US")
        return voices.map { v in
            let of = english.localizedString(forIdentifier: v.language) ?? v.language
            return Voice(id: v.identifier, name: shared[v.name] == nil ? v.name : "\(v.name) (\(of))", language: v.language)
        }
    }

    /// The phone's voice kept under `name`, when it has it.
    static func voice(named name: String) -> AVSpeechSynthesisVoice? {
        all().first { $0.name == name }.flatMap { AVSpeechSynthesisVoice(identifier: $0.id) }
    }
}

/// The voice a bot's replies are read aloud in, saved with the page.
struct BotVoiceSection: View {
    /// Empty for the phone's own voice.
    @Binding var voice: String
    @State private var picking = false

    var body: some View {
        PageSection(footer: String(localized: "The voice Read aloud gives this bot's replies. A phone or a computer that lacks it reads in its own voice. A text-to-speech model chosen under Settings reads instead of it.")) {
            PageRow(label: String(localized: "bot.voice", defaultValue: "Voice"), value: voice.isEmpty ? String(localized: "This phone's voice") : voice) { picking = true }
        }
        .sheet(isPresented: $picking) { VoicePicker(voice: $voice) }
    }
}

/// The phone's voices, those of the app's language first; one pressed is picked and heard.
private struct VoicePicker: View {
    @Binding var voice: String
    @State private var voices: [PhoneVoices.Voice] = []
    @State private var find = ""
    @State private var all = false
    @State private var speaker = AVSpeechSynthesizer()
    @Environment(\.dismiss) private var dismiss

    private static let first = 6

    var body: some View {
        let own = Locale.current.language.languageCode?.identifier ?? "en"
        let mine = voices.filter { $0.language.hasPrefix(own) }
        let rest = voices.filter { !$0.language.hasPrefix(own) }
        let found = voices.filter { holds("\($0.name) \(language($0))", typed: find) }
        NavigationStack {
            Page(title: String(localized: "bot.voice", defaultValue: "Voice")) {
                SearchField(text: $find, prompt: String(localized: "Search"))
                if find.typed.isEmpty {
                    PageSection {
                        row(String(localized: "This phone's voice"), picked: voice.isEmpty) { voice = ""; hear(nil) }
                        // One kept from another device stays chosen, marked as missing here.
                        if !voice.isEmpty, !voices.isEmpty, !voices.contains(where: { $0.name == voice }) {
                            RowDivider()
                            row(voice, detail: String(localized: "not on this phone"), picked: true) {}
                        }
                    }
                    if !mine.isEmpty { list(mine) }
                    list(all ? rest : Array(rest.prefix(Self.first)), title: String(localized: "Other languages"), more: all ? 0 : rest.count)
                } else if found.isEmpty {
                    PageSection { PageRow(label: String(localized: "Nothing matches.")) }
                } else {
                    list(found)
                }
            }
            .toolbar { ToolbarItem(placement: .confirmationAction) { Button("Done") { dismiss() } } }
        }
        .task { if voices.isEmpty { voices = PhoneVoices.all().sorted { $0.name.localizedStandardCompare($1.name) == .orderedAscending } } }
        .onDisappear { speaker.stopSpeaking(at: .immediate) }
    }

    func list(_ voices: [PhoneVoices.Voice], title: String? = nil, more: Int = 0) -> some View {
        PageSection(title: title) {
            ForEach(Array(voices.enumerated()), id: \.element.id) { i, v in
                if i > 0 { RowDivider() }
                row(v.name, detail: language(v), picked: voice == v.name) { voice = v.name; hear(v) }
            }
            if more > voices.count {
                RowDivider()
                PageRow(label: String(localized: "Show all (\(more))")) { all = true }
            }
        }
    }

    func language(_ v: PhoneVoices.Voice) -> String { Locale.current.localizedString(forIdentifier: v.language) ?? v.language }

    func row(_ name: String, detail: String? = nil, picked: Bool, pick: @escaping () -> Void) -> some View {
        Button(action: pick) {
            HStack(spacing: 12) {
                VStack(alignment: .leading, spacing: 2) {
                    Text(verbatim: name).font(.system(size: 17)).foregroundStyle(Palette.foreground)
                    if let detail { Text(verbatim: detail).font(.system(size: 15)).foregroundStyle(Palette.mutedText) }
                }
                Spacer(minLength: 8)
                if picked { Glyph.check.image(20).foregroundStyle(Palette.foreground) }
            }
            .padding(.horizontal, 16).padding(.vertical, 10).frame(minHeight: 52)
            .contentShape(Rectangle())
        }
        .buttonStyle(Pressed(shape: Rectangle()))
        .accessibilityAddTraits(picked ? .isSelected : [])
    }

    func hear(_ v: PhoneVoices.Voice?) {
        speaker.stopSpeaking(at: .immediate)
        let line = AVSpeechUtterance(string: String(localized: "Hello, this is how I sound."))
        line.voice = v.flatMap { AVSpeechSynthesisVoice(identifier: $0.id) } ?? AVSpeechSynthesisVoice(language: Locale.current.identifier(.bcp47))
        line.rate = min(AVSpeechUtteranceMaximumSpeechRate, AVSpeechUtteranceDefaultSpeechRate * Pace.now.rate)
        speaker.speak(line)
    }
}
