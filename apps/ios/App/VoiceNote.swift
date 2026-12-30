import AVFoundation
import OrbKit
import SwiftUI

/// Whether a file is a voice note, named as the server tells one from other audio: `voice-<id>.<ext>`.
func isVoiceNote(_ name: String) -> Bool {
    let name = name.lowercased()
    guard name.hasPrefix("voice-"), let ext = name.split(separator: ".").last else { return false }
    return ["ogg", "oga", "opus", "m4a", "mp3", "wav", "webm"].contains(String(ext))
}

/// A voice note recorded in a chat: AAC in an `.m4a` file, sent as `voice-<id>.m4a`, which the server takes as a
/// voice note and gives the bot as the words said too.
@MainActor @Observable
final class VoiceNote {
    /// The longest note: the server sends at most 24 MB to be written out, and AAC at this rate stays well under it.
    static let longest: TimeInterval = 10 * 60

    private(set) var recording = false
    /// What is recorded is to be written out into the field rather than sent as it is.
    private(set) var dictating = false
    private(set) var started: Date?
    /// The recorder stopped by itself: the note reached its longest, or a call took the microphone. What was
    /// recorded is kept for the person to send.
    private(set) var stopped: Date?
    private var recorder: AVAudioRecorder?
    private var ending: Ended?
    private var interruptions: NSObjectProtocol?
    private var file: URL?
    private var sound = NoteSound()
    /// Nothing comes from the microphone: the strip says so while there is still time to say it again.
    private(set) var muted = false
    private var meter: Timer?

    /// What a stopped recording gave.
    enum Finished {
        case note(name: String, data: Data)
        /// Too short to hold words.
        case tooShort
        /// Long enough, but nothing was heard.
        case silent
        /// Nothing came from the microphone at all.
        case muted
    }

    /// Starts recording, once the person allowed the microphone; what went wrong otherwise. The first time, the
    /// phone asks for the microphone, and the person may start writing meanwhile: `wanted` says whether a note is
    /// still what they want once it answers.
    func start(dictating: Bool = false, wanted: () -> Bool) async -> String? {
        guard await AVAudioApplication.requestRecordPermission() else {
            return String(localized: "OpenRustBot may not use the microphone. Allow it in Settings to send voice notes.")
        }
        guard wanted(), !recording else { return nil }
        do {
            let session = AVAudioSession.sharedInstance()
            try session.setCategory(.playAndRecord, mode: .spokenAudio, options: [.defaultToSpeaker, .allowBluetoothHFP])
            try session.setActive(true)
            let url = FileManager.default.temporaryDirectory.appending(path: "voice-\(UUID().uuidString).m4a")
            let settings: [String: Any] = [
                AVFormatIDKey: Int(kAudioFormatMPEG4AAC),
                AVSampleRateKey: 24_000,
                AVNumberOfChannelsKey: 1,
                AVEncoderBitRateKey: 48_000,
            ]
            let recorder = try AVAudioRecorder(url: url, settings: settings)
            recorder.isMeteringEnabled = true
            let ending = Ended { [weak self] in
                guard let self, self.recording, self.stopped == nil else { return }
                self.stopped = Date()
            }
            recorder.delegate = ending
            self.ending = ending
            // A call or another app taking the microphone only pauses the recorder: it is stopped here so that what
            // was caught is a whole file, and the strip says so.
            interruptions = NotificationCenter.default.addObserver(forName: AVAudioSession.interruptionNotification, object: session, queue: .main) { [weak self] note in
                let began = (note.userInfo?[AVAudioSessionInterruptionTypeKey] as? UInt).flatMap(AVAudioSession.InterruptionType.init) == .began
                guard began else { return }
                MainActor.assumeIsolated { self?.interrupted() }
            }
            guard recorder.record(forDuration: Self.longest) else { return Self.taken }
            self.recorder = recorder
            file = url
            started = Date()
            recording = true
            self.dictating = dictating
            sound = NoteSound()
            muted = false
            let meter = Timer(timeInterval: 0.1, repeats: true) { [weak self] _ in
                MainActor.assumeIsolated { self?.measure() }
            }
            // In the common modes, as the default one stands still while the person scrolls the chat, and a voice not
            // measured would be taken for a muted microphone.
            RunLoop.main.add(meter, forMode: .common)
            self.meter = meter
            return nil
        } catch let error as NSError where Self.takenCodes.contains(error.code) {
            return Self.taken
        } catch {
            return String(localized: "The recording could not start: \(error.localizedDescription)")
        }
    }

    /// Said when something else holds the microphone: the phone's own words for it are only a number.
    private static var taken: String {
        String(localized: "The recording could not start. A call or another app may be using the microphone: end it, then try again.")
    }

    /// How the audio session refuses while a call or another app holds the microphone.
    private static let takenCodes = [
        AVAudioSession.ErrorCode.insufficientPriority, .cannotInterruptOthers, .isBusy, .siriIsRecording, .cannotStartRecording,
    ].map(\.rawValue)

    private func measure() {
        guard let recorder, recorder.isRecording else { return }
        recorder.updateMeters()
        sound.measured(recorder.peakPower(forChannel: 0))
        let muted = sound.tellsMuted(after: recorder.currentTime)
        if muted != self.muted { self.muted = muted }
    }

    /// Stops recording and gives the note's name and bytes, unless it was too short to hold words or held only
    /// silence. One never measured is sent: nothing says it was quiet.
    func finish() -> Finished {
        // From the start rather than the recorder's own clock, which reads nought once it stopped by itself (at the
        // longest note, or when a call took the microphone).
        let length = started.map { (stopped ?? Date()).timeIntervalSince($0) } ?? 0
        measure()
        recorder?.stop()
        defer { reset() }
        guard length >= 0.5, let file, let data = try? Data(contentsOf: file) else { return .tooShort }
        return switch sound.held(after: length) {
        case .sound: .note(name: file.lastPathComponent, data: data)
        case .quiet: .silent
        case .nothing: .muted
        }
    }

    private func interrupted() {
        guard recording, stopped == nil else { return }
        stopped = Date()
        recorder?.stop()
    }

    /// Stops recording and throws the note away.
    func cancel() {
        recorder?.stop()
        reset()
    }

    private func reset() {
        meter?.invalidate()
        meter = nil
        if let file { try? FileManager.default.removeItem(at: file) }
        recorder = nil
        ending = nil
        if let interruptions { NotificationCenter.default.removeObserver(interruptions) }
        interruptions = nil
        file = nil
        started = nil
        stopped = nil
        recording = false
        dictating = false
        muted = false
        try? AVAudioSession.sharedInstance().setActive(false, options: .notifyOthersOnDeactivation)
    }
}

/// Tells the note that its recorder stopped, on the main actor.
private final class Ended: NSObject, AVAudioRecorderDelegate {
    let ended: @MainActor @Sendable () -> Void

    init(_ ended: @escaping @MainActor @Sendable () -> Void) {
        self.ended = ended
    }

    func audioRecorderDidFinishRecording(_ recorder: AVAudioRecorder, successfully flag: Bool) {
        let ended = ended
        Task { @MainActor in ended() }
    }
}

/// The strip that stands in for the composer's field while a note is recorded: how long it runs, and a way to throw
/// it away. The send button sends it.
struct RecordingStrip: View {
    let started: Date
    /// When the recorder stopped by itself; the clock stops there and the strip says to send the note.
    var stopped: Date? = nil
    /// Nothing comes from the microphone.
    var muted = false
    /// The words go into the field instead of the recording being sent.
    var dictating = false
    let cancel: () -> Void

    var body: some View {
        HStack(spacing: 10) {
            Button("Cancel", glyph: .x, action: cancel)
                .labelStyle(.iconOnly)
                .foregroundStyle(Palette.mutedText)
                .frame(width: 36, height: 36)
            Circle().fill(Palette.destructive).frame(width: 10, height: 10)
            TimelineView(.periodic(from: started, by: 1)) { context in
                let seconds = Int((stopped ?? context.date).timeIntervalSince(started))
                Text(verbatim: String(format: "%d:%02d", seconds / 60, seconds % 60))
                    .font(.system(size: 17).monospacedDigit())
                    .foregroundStyle(Palette.foreground)
            }
            if stopped != nil {
                Text(dictating ? "Recording stopped: add its words" : "Recording stopped: send the note").font(.system(size: 15)).foregroundStyle(Palette.amber).lineLimit(1)
            } else if muted {
                Text("No sound is coming from the microphone").font(.system(size: 15)).foregroundStyle(Palette.amber).lineLimit(2)
            } else {
                Text(dictating ? "Say your message" : "Recording a voice note").font(.system(size: 15)).foregroundStyle(Palette.mutedText).lineLimit(1)
            }
            Spacer(minLength: 0)
        }
        .padding(.vertical, 7)
    }
}
