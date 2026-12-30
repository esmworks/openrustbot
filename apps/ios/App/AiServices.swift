import AVFoundation
import OrbKit
import SwiftUI

/// The models the person's work calls besides the bots' own: those that find notes by meaning, hear, speak, and make
/// pictures and videos. Each is the person's own and goes through a provider they have a key for.
struct AiServices: View {
    let api: Api
    @State private var providers: [ModelSource]?
    @State private var memory: MemorySettings?
    @State private var voice: VoiceSettings?
    @State private var media: MediaSettings?
    @State private var why: String?

    var body: some View {
        VStack(alignment: .leading, spacing: 20) {
            SettingsNote(text: String(localized: "Models your work calls besides the bots' own. Each goes through a provider whose key is saved under Providers, and each is yours alone. Those that read your notes or voice are off until you choose them, because what they read goes to that provider; pictures and videos are made only when a bot is asked, by the provider you choose or else the first with a key."))
            if let providers {
                if let memory {
                    ServiceCard(api: api, kind: .embeddings, providers: providers, saved: memory.embeddings, extra: "") { model, _ in
                        let kept = try await api.editMemorySettings(EditMemorySettings(embeddings: model))
                        self.memory = kept
                        return (kept.embeddings, "")
                    }
                }
                if let voice {
                    ServiceCard(api: api, kind: .transcription, providers: providers, saved: voice.transcription, extra: voice.dictationLanguage ?? "") { model, language in
                        let kept = try await api.editVoiceSettings(EditVoiceSettings(transcription: model, dictationLanguage: language))
                        return (kept.transcription, kept.dictationLanguage ?? "")
                    }
                    ServiceCard(api: api, kind: .speech, providers: providers, saved: voice.speech ?? "", extra: voice.speechVoice ?? "") { model, name in
                        let kept = try await api.editVoiceSettings(EditVoiceSettings(speech: model, speechVoice: name))
                        return (kept.speech ?? "", kept.speechVoice ?? "")
                    }
                    ServiceCard(api: api, kind: .live, providers: providers, saved: voice.live ?? "", extra: voice.liveVoice ?? "") { model, name in
                        let kept = try await api.editVoiceSettings(EditVoiceSettings(live: model, liveVoice: name))
                        return (kept.live ?? "", kept.liveVoice ?? "")
                    }
                }
                if let media {
                    ServiceCard(api: api, kind: .image, providers: providers, saved: media.image, extra: "") { model, _ in
                        (try await api.editMediaSettings(EditMediaSettings(image: model)).image, "")
                    }
                    ServiceCard(api: api, kind: .video, providers: providers, saved: media.video ?? "", extra: "") { model, _ in
                        (try await api.editMediaSettings(EditMediaSettings(video: model)).video ?? "", "")
                    }
                }
            } else if why == nil {
                ProgressView().frame(maxWidth: .infinity, minHeight: 52)
            }
            if let why { SettingsNote(text: why, failed: true) }
        }
        .task {
            attempt { why = $0 } _: {
                memory = try? await api.memorySettings()
                voice = try? await api.voiceSettings()
                media = try? await api.mediaSettings()
                providers = try await ModelSources.load(api).providers.filter { $0.id != "anthropic" }
            }
        }
    }
}

/// What a service does, in words, with the model each provider usually does it with.
enum ServiceKind {
    case embeddings, transcription, speech, live, image, video

    var title: String {
        switch self {
        case .embeddings: String(localized: "Search by meaning")
        case .transcription: String(localized: "Speech to text")
        case .speech: String(localized: "Text to speech")
        case .live: String(localized: "Live voice for calls")
        case .image: String(localized: "Pictures")
        case .video: String(localized: "Videos")
        }
    }

    var about: String {
        switch self {
        case .embeddings: String(localized: "Bots find notes by what they mean, not only by their words: a search for “wife” finds the note “Ayşe, my wife”. Ollama's bge-m3 works through your own endpoint.")
        case .transcription: String(localized: "Turns what you dictate, and voice notes from Telegram and WhatsApp, into text the bot reads.")
        case .speech: String(localized: "Reads replies aloud in this voice instead of the phone's own. For Google, add https://texttospeech.googleapis.com/v1 as your own endpoint with a key from Google Cloud, then pick model chirp3-hd and a voice like tr-TR-Chirp3-HD-Kore.")
        case .live: String(localized: "Call a bot from the chat and talk with it. This voice only listens and speaks: what you ask goes to the chat as your message, the bot does the work there, and the voice says its answer. The call's audio goes to this provider with your key; nothing of the chat or the bot's notes does.")
        case .image: String(localized: "Bots make a picture when asked and show it in the chat. With nothing chosen, the first of OpenAI, xAI and Google Gemini that has a key makes it with its usual model. Each picture is paid for with that key.")
        case .video: String(localized: "Bots make a short video when asked. With nothing chosen, the first of xAI and Google Gemini that has a key makes it. Gemini picks the length itself and makes no square videos.")
        }
    }

    var noProvider: String {
        switch self {
        case .image: String(localized: "Add a key for OpenAI, xAI or Google Gemini under Providers; bots make pictures with it.")
        case .video: String(localized: "Add a key for xAI or Google Gemini under Providers; bots make videos with it.")
        case .live: String(localized: "Add a Google Gemini or OpenAI key under Providers to call your bots.")
        default: String(localized: "Connect a provider under Providers first; its key is used here too.")
        }
    }

    var example: String {
        switch self {
        case .embeddings: String(localized: "Model, e.g. text-embedding-3-small or bge-m3")
        case .transcription: String(localized: "Model, e.g. gpt-4o-mini-transcribe or whisper-1")
        case .speech: String(localized: "Model, e.g. gpt-4o-mini-tts or chirp3-hd")
        case .live: String(localized: "Model, e.g. gemini-4-live or gpt-live-1.1")
        case .image: String(localized: "Model, e.g. gpt-image-2 or gemini-3.1-flash-image")
        case .video: String(localized: "Model, e.g. grok-imagine-video-1.5 or gemini-omni-1.1-flash")
        }
    }

    /// The only providers that can do it, when not every one can.
    var only: [String]? {
        switch self {
        case .image: ["openai", "xai", "gemini"]
        case .video: ["xai", "gemini"]
        case .live: ["gemini", "openai"]
        default: nil
        }
    }

    /// What no choice means: made by whichever provider can, or off.
    var none: String { self == .image || self == .video ? String(localized: "Automatic") : String(localized: "Off") }

    /// The model a provider usually does it with, and its voice; put in the fields when the provider is picked.
    func usual(_ provider: String) -> (model: String, voice: String)? {
        switch (self, provider) {
        case (.embeddings, "openai"): ("text-embedding-3-small", "")
        case (.transcription, "openai"): ("gpt-4o-mini-transcribe", "")
        case (.speech, "openai"): ("gpt-4o-mini-tts", "alloy")
        case (.live, "gemini"): ("gemini-4-live", "")
        case (.live, "openai"): ("gpt-live-1.1", "marin")
        case (.image, "openai"): ("gpt-image-2", "")
        case (.image, "xai"): ("grok-imagine-image-2.0", "")
        case (.image, "gemini"): ("gemini-3.1-flash-image", "")
        case (.video, "xai"): ("grok-imagine-video-1.5", "")
        case (.video, "gemini"): ("gemini-omni-1.1-flash", "")
        default: nil
        }
    }
}

/// One service: its provider, its model and, where it has one, its voice or language; saved with its own button.
private struct ServiceCard: View {
    let api: Api
    let kind: ServiceKind
    let providers: [ModelSource]
    /// Sends the model and the voice or language, and gives them as the server kept them.
    let save: @MainActor (String, String) async throws -> (String, String)
    @State private var saved: (model: String, extra: String)
    @State private var source: String
    @State private var model: String
    @State private var extra: String
    @State private var ownVoice = false
    @State private var busy = false
    @State private var note = Saved.nothing
    @State private var player: AVAudioPlayer?

    init(api: Api, kind: ServiceKind, providers: [ModelSource], saved: String, extra: String, save: @escaping @MainActor (String, String) async throws -> (String, String)) {
        self.api = api
        self.kind = kind
        self.providers = providers.filter { kind.only?.contains($0.id) != false }
        self.save = save
        _saved = State(initialValue: (saved, extra))
        let now = ModelSource.split(saved)
        _source = State(initialValue: now.source)
        _model = State(initialValue: now.model)
        _extra = State(initialValue: extra)
    }

    var written: String { source.isEmpty ? "" : "\(source)/\(model.typed)" }
    var changed: Bool { written != saved.model || extra.typed != saved.extra }

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            PageSection(title: kind.title, footer: kind.about) {
                if providers.isEmpty, source.isEmpty {
                    PageRow(label: kind.noProvider)
                } else {
                    MenuRow(label: String(localized: "Provider"), value: source.isEmpty ? kind.none : providers.first { $0.id == source }?.name ?? source) {
                        MenuChoice(title: kind.none, picked: source.isEmpty) { pick("") }
                        ForEach(providers) { p in MenuChoice(title: p.name, picked: p.id == source) { pick(p.id) } }
                    }
                    if !source.isEmpty {
                        RowDivider()
                        // Written by hand: a provider's list is of the models that chat, which these are not.
                        SettingsFieldRow(label: String(localized: "Model"), text: $model, placeholder: kind.example)
                        extras
                    }
                }
            }
            if changed {
                SaveButton(busy: busy) { Task { await keep() } }
            } else if kind == .speech, !saved.model.isEmpty {
                Button("Try", glyph: .volume2) { Task { await hear() } }.buttonStyle(SoftButton()).disabled(busy)
            }
            switch note {
            case .nothing: EmptyView()
            case .done: SettingsNote(text: String(localized: "Saved."))
            case .failed(let why): SettingsNote(text: why, failed: true)
            }
        }
        .onDisappear { player?.stop() }
    }

    @ViewBuilder var extras: some View {
        switch kind {
        case .transcription:
            RowDivider()
            SettingsFieldRow(label: String(localized: "Language"), text: $extra, placeholder: String(localized: "e.g. tr"),
                             hint: String(localized: "The language you speak in recordings, two letters (tr, en); empty is the app's language."))
        case .speech:
            RowDivider()
            SettingsFieldRow(label: String(localized: "Voice"), text: $extra, placeholder: String(localized: "e.g. alloy or tr-TR-Chirp3-HD-Kore"),
                             hint: String(localized: "The voice's name as the provider writes it; empty is the provider's own."))
        case .live where source == "openai":
            RowDivider()
            // OpenAI's live voices are picked from a list, as its console offers them; others are written by name.
            SettingsChoiceRow(label: String(localized: "Voice"), choices: LiveVoices.choices(), value: liveVoice)
            if LiveVoices.writesOwn(ownVoice, extra) {
                RowDivider()
                SettingsFieldRow(label: String(localized: "Voice name"), text: $extra, placeholder: String(localized: "e.g. marin"),
                                 hint: String(localized: "For a voice OpenAI added that the list doesn't have yet: its name as OpenAI's console shows it."))
            }
        case .live:
            RowDivider()
            SettingsFieldRow(label: String(localized: "Voice"), text: $extra, placeholder: "Kore",
                             hint: String(localized: "The voice it speaks in, like Kore for Gemini or marin for OpenAI. Empty is the provider's own. A change applies to the next call."))
        default: EmptyView()
        }
    }

    /// The list's choice for the voice written: a listed voice, OpenAI's own when none, or writing another.
    private var liveVoice: Binding<String> {
        Binding(
            get: { LiveVoices.writesOwn(ownVoice, extra) ? LiveVoices.other : (LiveVoices.listed(extra)?.id ?? "") },
            set: { chosen in
                if chosen == LiveVoices.other {
                    // The field starts empty rather than with a listed name, which would read as that voice chosen.
                    if LiveVoices.listed(extra) != nil { extra = "" }
                    ownVoice = true
                } else {
                    extra = chosen
                    ownVoice = false
                }
            }
        )
    }

    func pick(_ id: String) {
        guard id != source else { return }
        source = id
        // Another provider knows neither the model nor the voice of the one before; a language is the person's own.
        let usual = kind.usual(id)
        model = usual?.model ?? ""
        if kind != .transcription { extra = usual?.voice ?? "" }
        ownVoice = false
        note = .nothing
    }

    func keep() async {
        guard source.isEmpty || !model.typed.isEmpty else {
            note = .failed(String(localized: "Pick a model"))
            return
        }
        busy = true
        defer { busy = false }
        let sent = (written, extra.typed)
        do {
            let kept = try await save(sent.0, sent.1)
            // An older server answers without the setting it does not know.
            guard kept.0 == sent.0 else {
                note = .failed(String(localized: "The server did not keep this setting; it may be older than this app. Update the server and try again."))
                return
            }
            saved = (kept.0, kept.1)
            extra = kept.1
            note = .done
        } catch { note = .failed(error.localizedDescription) }
    }

    func hear() async {
        busy = true
        defer { busy = false }
        do {
            let audio = try await api.speak(String(localized: "Hello, this is how replies will sound."))
            try AVAudioSession.sharedInstance().setCategory(.playback, mode: .spokenAudio)
            let sound = try AVAudioPlayer(data: audio)
            player = sound
            sound.play()
            note = .nothing
        } catch { note = .failed(error.localizedDescription) }
    }
}
