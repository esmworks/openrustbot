import AVFoundation
import NaturalLanguage
import OrbKit
import SwiftUI

/// Reads a reply aloud: in the voice of the person's text-to-speech model, which the server makes with their key, or
/// in the phone's own voice when no such model is chosen. One reply at a time.
@MainActor @Observable
final class ReadAloud {
    /// The message being read, or whose audio is on its way.
    private(set) var reading: String?
    private var player: AVAudioPlayer?
    private var voice: AVSpeechSynthesizer?
    private var ended: Ended?
    private var fetching: Task<Void, Never>?
    private var interruptions: NSObjectProtocol?

    /// Reads `words` for `message` in `chosen`, the bot's own voice, or stops when that one is being read. `failed` says
    /// why it could not.
    func toggle(_ message: String, words: String, chosen: String?, api: Api, failed: @escaping (String) -> Void) {
        let again = reading == message
        stop()
        guard !again else { return }
        let said = MessageWords.spoken(words)
        reading = message
        fetching = Task {
            do {
                let settings = try? await api.voiceSettings()
                let audio = (settings?.speech ?? "").isEmpty ? nil : try await api.speak(said)
                guard !Task.isCancelled, reading == message else { return }
                try start(said, chosen: chosen, audio: audio)
            } catch {
                guard !Task.isCancelled, reading == message else { return }
                stop()
                failed(String(localized: "Could not read aloud: \(error.localizedDescription)"))
            }
        }
    }

    private func start(_ words: String, chosen: String?, audio: Data?) throws {
        let session = AVAudioSession.sharedInstance()
        try session.setCategory(.playback, mode: .spokenAudio)
        try session.setActive(true)
        // A phone call or another app's sound ends the reading, as it cannot go on from the middle of a sentence.
        interruptions = NotificationCenter.default.addObserver(forName: AVAudioSession.interruptionNotification, object: session, queue: .main) { [weak self] _ in
            MainActor.assumeIsolated { self?.stop() }
        }
        let ended = Ended()
        // The end of a reading stopped meanwhile may come after the next one began, and is not that one's.
        ended.done = { [weak self, weak ended] in if let self, self.ended === ended { self.stop() } }
        self.ended = ended
        if let audio {
            let player = try AVAudioPlayer(data: audio)
            player.delegate = ended
            player.enableRate = true
            player.rate = Pace.now.rate
            self.player = player
            player.play()
        } else {
            let voice = AVSpeechSynthesizer()
            voice.delegate = ended
            let line = AVSpeechUtterance(string: words)
            // The bot's own voice when the phone has it; else one in the language the reply is written in, which need not
            // be the phone's.
            if let own = chosen.flatMap(PhoneVoices.voice(named:)) {
                line.voice = own
            } else if let language = NLLanguageRecognizer.dominantLanguage(for: words) {
                line.voice = AVSpeechSynthesisVoice(language: language.rawValue)
            }
            line.rate = min(AVSpeechUtteranceMaximumSpeechRate, AVSpeechUtteranceDefaultSpeechRate * Pace.now.rate)
            self.voice = voice
            voice.speak(line)
        }
    }

    func stop() {
        guard reading != nil else { return }
        reading = nil
        fetching?.cancel()
        fetching = nil
        // Let go of first: stopping calls back, and the next reading must not be ended by it.
        player?.delegate = nil
        voice?.delegate = nil
        ended = nil
        let sounding = player != nil || voice != nil
        player?.stop()
        voice?.stopSpeaking(at: .immediate)
        player = nil
        voice = nil
        if let interruptions { NotificationCenter.default.removeObserver(interruptions) }
        interruptions = nil
        if sounding { try? AVAudioSession.sharedInstance().setActive(false, options: .notifyOthersOnDeactivation) }
    }

    /// Tells when the reading reached its end.
    @MainActor private final class Ended: NSObject, AVAudioPlayerDelegate, AVSpeechSynthesizerDelegate {
        var done: () -> Void = {}
        nonisolated func audioPlayerDidFinishPlaying(_: AVAudioPlayer, successfully _: Bool) { Task { @MainActor in done() } }
        nonisolated func speechSynthesizer(_: AVSpeechSynthesizer, didFinish _: AVSpeechUtterance) { Task { @MainActor in done() } }
    }
}
