@preconcurrency import AVFoundation
import OrbKit
import SwiftUI

/// A live voice call with a chat's bot: the microphone streams to the server, which talks with the person's live
/// voice, and what the voice says plays as it comes. What the person asks goes to the chat as their message and the bot
/// works on it there, so the chat on screen fills with the call's requests and answers.
///
/// The phone's voice processing cancels the voice's own sound from the microphone, so the person can talk over it on
/// the speaker.
@MainActor @Observable
final class LiveCall {
    enum Doing { case connecting, listening, speaking, working }

    let chat: String
    private(set) var began = Date()
    private(set) var ready = false
    private(set) var asked = 0
    private(set) var answered = 0
    /// Pieces of the voice scheduled and not yet played.
    private(set) var queued = 0
    /// Why the call ended, for the person, once it did; nil while it runs, or when they hung up themselves.
    private(set) var ended: String??

    var over: Bool { ended != nil }
    /// What the person is told about the call's end, if anything.
    var endedWords: String? { ended ?? nil }

    var doing: Doing {
        if !ready { return .connecting }
        if asked > answered { return .working }
        return queued > 0 ? .speaking : .listening
    }

    private var line: CallLine?
    private let engine = AVAudioEngine()
    private let player = AVAudioPlayerNode()
    private let voice = AVAudioFormat(commonFormat: .pcmFormatFloat32, sampleRate: CallLine.callRate, channels: 1, interleaved: false)!
    private var reading: Task<Void, Never>?
    private var interruptions: NSObjectProtocol?

    init(chat: String) {
        self.chat = chat
    }

    /// Starts the call; what went wrong otherwise.
    func start(api: Api) async -> String? {
        guard await AVAudioApplication.requestRecordPermission() else {
            return String(localized: "OpenRustBot may not use the microphone. Allow it in Settings to call your bots.")
        }
        // Hung up while the phone asked for the microphone.
        guard ended == nil else { return nil }
        do {
            let session = AVAudioSession.sharedInstance()
            try session.setCategory(.playAndRecord, mode: .voiceChat, options: [.defaultToSpeaker, .allowBluetoothHFP])
            try session.setActive(true)
            let line = try await api.voiceCall(chat: chat)
            // Hung up while the call was opening: nothing is started, and the line goes.
            guard ended == nil else {
                line.close()
                stop()
                return nil
            }
            self.line = line
            let input = engine.inputNode
            try input.setVoiceProcessingEnabled(true)
            engine.attach(player)
            engine.connect(player, to: engine.mainMixerNode, format: voice)
            let heard = input.outputFormat(forBus: 0)
            guard let pump = MicPump(from: heard, line: line) else { throw CallError.noConverter }
            input.installTap(onBus: 0, bufferSize: 2_048, format: heard, block: MicPump.tap(pump))
            engine.prepare()
            try engine.start()
            player.play()
            began = Date()
            interruptions = NotificationCenter.default.addObserver(forName: AVAudioSession.interruptionNotification, object: session, queue: .main) { [weak self] note in
                let began = (note.userInfo?[AVAudioSessionInterruptionTypeKey] as? UInt).flatMap(AVAudioSession.InterruptionType.init) == .began
                guard began else { return }
                // A phone call or another app took the audio: the call cannot go on without it.
                MainActor.assumeIsolated { self?.finish(String(localized: "The call ended: another app took the microphone.")) }
            }
            reading = Task { [weak self] in await self?.read(line) }
            return nil
        } catch {
            stop()
            return String(format: String(localized: "The call stopped: %@"), error.localizedDescription)
        }
    }

    /// Hangs up.
    func hangUp() {
        line?.hangUp()
        finish(nil)
    }

    private func read(_ line: CallLine) async {
        do {
            while !Task.isCancelled {
                switch try await line.receive() {
                case .audio(let data): play(data)
                case .said(let said): heard(said)
                }
                if ended != nil { return }
            }
        } catch {
            guard ended == nil else { return }
            finish(refusal(line.refused) ?? String(format: String(localized: "The call stopped: %@"), error.localizedDescription))
        }
    }

    private func heard(_ said: CallSays) {
        switch said {
        case .ready: ready = true
        case .interrupted:
            // The person spoke over the voice: what it had not said yet is dropped.
            player.stop()
            queued = 0
            player.play()
        case .asked: asked += 1
        case .answered: answered += 1
        case .ended(let end): finish(Self.words(end.reason, detail: end.detail))
        default: break
        }
    }

    /// What the person is told when the call ends by itself; nothing for their own hang-up.
    static func words(_ reason: CallEnd, detail: String?) -> String? {
        switch reason {
        case .hungUp: nil
        case .timeUp: String(localized: "The call reached its 30 minutes and ended.")
        case .quiet: String(localized: "The call ended: nothing reached the server from this phone for a minute.")
        case .failed: String(format: String(localized: "The call stopped: %@"), detail ?? "")
        default: String(localized: "The call ended.")
        }
    }

    /// The server's refusal, by its status: the WebSocket does not bring its words.
    private func refusal(_ status: Int?) -> String? {
        switch status {
        case nil: nil
        case 403: String(localized: "The call could not start: the bot reached its spending limit.")
        case 409: String(localized: "The call could not start: another call is on, or the live voice in Settings has no provider key.")
        default: String(format: String(localized: "The call could not start: the server answered %d."), status ?? 0)
        }
    }

    private func play(_ data: Data) {
        let frames = data.count / 2
        guard frames > 0, let buffer = AVAudioPCMBuffer(pcmFormat: voice, frameCapacity: AVAudioFrameCount(frames)), let out = buffer.floatChannelData?[0] else { return }
        buffer.frameLength = AVAudioFrameCount(frames)
        data.withUnsafeBytes { raw in
            for i in 0..<frames {
                out[i] = Float(Int16(littleEndian: raw.loadUnaligned(fromByteOffset: i * 2, as: Int16.self))) / 32_768
            }
        }
        queued += 1
        player.scheduleBuffer(buffer, completionCallbackType: .dataPlayedBack, completionHandler: Self.played(self))
    }

    /// Counts a piece of the voice played, called on the audio thread.
    nonisolated private static func played(_ call: LiveCall) -> @Sendable (AVAudioPlayerNodeCompletionCallbackType) -> Void {
        { [weak call] _ in
            Task { @MainActor in
                if let call, call.queued > 0 { call.queued -= 1 }
            }
        }
    }

    private func finish(_ why: String?) {
        guard ended == nil else { return }
        ended = .some(why)
        stop()
    }

    private func stop() {
        reading?.cancel()
        if let interruptions { NotificationCenter.default.removeObserver(interruptions) }
        interruptions = nil
        engine.inputNode.removeTap(onBus: 0)
        player.stop()
        engine.stop()
        line?.close()
        line = nil
        try? AVAudioSession.sharedInstance().setActive(false, options: .notifyOthersOnDeactivation)
    }

    enum CallError: LocalizedError {
        case noConverter
        var errorDescription: String? { String(localized: "This phone's microphone cannot be turned into the call's sound.") }
    }
}

/// Turns the microphone into the call's sound and sends it, on the audio thread.
private final class MicPump: @unchecked Sendable {
    let converter: AVAudioConverter
    let out: AVAudioFormat
    let line: CallLine
    let ratio: Double

    init?(from heard: AVAudioFormat, line: CallLine) {
        guard let out = AVAudioFormat(commonFormat: .pcmFormatInt16, sampleRate: CallLine.callRate, channels: 1, interleaved: true),
              let converter = AVAudioConverter(from: heard, to: out) else { return nil }
        self.converter = converter
        self.out = out
        self.line = line
        ratio = CallLine.callRate / heard.sampleRate
    }

    /// The tap's block, made outside the main actor: the audio thread calls it.
    nonisolated static func tap(_ pump: MicPump) -> AVAudioNodeTapBlock {
        { buffer, _ in pump.feed(buffer) }
    }

    func feed(_ buffer: AVAudioPCMBuffer) {
        let capacity = AVAudioFrameCount(Double(buffer.frameLength) * ratio) + 32
        guard let converted = AVAudioPCMBuffer(pcmFormat: out, frameCapacity: capacity) else { return }
        var given = false
        var error: NSError?
        converter.convert(to: converted, error: &error) { _, status in
            if given {
                status.pointee = .noDataNow
                return nil
            }
            given = true
            status.pointee = .haveData
            return buffer
        }
        guard error == nil, converted.frameLength > 0, let samples = converted.int16ChannelData?[0] else { return }
        line.send(audio: Data(bytes: samples, count: Int(converted.frameLength) * 2))
    }
}

/// The bar that takes the composer's place during a call: how long it runs, what it does now, and hanging up.
struct CallBar: View {
    let call: LiveCall

    var body: some View {
        HStack(spacing: 12) {
            Glyph.phone.image(18)
                .foregroundStyle(call.doing == .speaking ? Palette.brand : Palette.foreground)
            TimelineView(.periodic(from: call.began, by: 1)) { context in
                Text(Self.clock(context.date.timeIntervalSince(call.began)))
                    .monospacedDigit()
                    .foregroundStyle(Palette.foreground)
            }
            Text(status).foregroundStyle(Palette.mutedText)
            Spacer(minLength: 0)
            Button { call.hangUp() } label: {
                Glyph.phoneOff.image(20)
                    .foregroundStyle(.white)
                    .frame(width: 36, height: 36)
                    .background(Color.red, in: Circle())
            }
            .accessibilityLabel(Text("Hang up"))
        }
        .font(.system(size: 16))
        .padding(.horizontal, 14)
        .padding(.vertical, 8)
        .background(Palette.muted, in: RoundedRectangle(cornerRadius: 22))
        .padding(.horizontal, 12)
        .padding(.vertical, 8)
    }

    var status: String {
        switch call.doing {
        case .connecting: String(localized: "Connecting…")
        case .listening: String(localized: "Listening")
        case .speaking: String(localized: "Speaking")
        case .working: String(localized: "The bot is working")
        }
    }

    static func clock(_ seconds: TimeInterval) -> String {
        let s = max(0, Int(seconds))
        return String(format: "%d:%02d", s / 60, s % 60)
    }
}
