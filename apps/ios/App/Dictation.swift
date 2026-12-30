import OrbKit
import SwiftUI

/// Speaking a message instead of typing it: the recording goes to the speech-to-text model the person chose, and its
/// words join the field, to be read over and changed before they are sent. A voice note is sent as it was said.
extension ChatView {
    func startDictating() {
        reader.stop()
        Task {
            if let why = await voice.start(dictating: true, wanted: { true }) { error = why }
        }
    }

    /// Ends the dictation and adds its words to the draft of the chat it was spoken in, also when the person has moved
    /// to another meanwhile.
    func finishDictating() {
        guard let chat = store.chat else { return voice.cancel() }
        switch voice.finish() {
        case .note(_, let data):
            writingOut = true
            Task {
                defer { writingOut = false }
                do {
                    let words = try await api.transcribe(data, mime: "audio/mp4", language: Api.language).trimmingCharacters(in: .whitespacesAndNewlines)
                    heard(words, in: chat)
                } catch { self.error = error.localizedDescription }
            }
        case .silent: error = String(localized: "No words were heard in the recording.")
        case .muted: error = String(localized: "No sound is coming from the microphone")
        case .tooShort: break
        }
    }

    private func heard(_ words: String, in chat: String) {
        guard !words.isEmpty else { return error = String(localized: "No words were heard in the recording.") }
        // The field may be asking for a secret by now, which spoken words must not become.
        guard store.chat == chat, secretQuestion == nil else { return store.addToDraft(words, in: chat) }
        let begun = draft.trimmingCharacters(in: .whitespacesAndNewlines)
        draft = begun.isEmpty ? words : begun + " " + words
        error = nil
    }
}
