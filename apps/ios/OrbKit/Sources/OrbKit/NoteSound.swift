import Foundation

/// How loud a voice note being recorded has been, in decibels under the loudest a recording can hold.
public struct NoteSound: Sendable {
    /// What a recording of some length held.
    public enum Held: Sendable, Equatable {
        /// A voice, or nothing says otherwise.
        case sound
        /// The microphone worked, but nobody spoke: a model given silence makes up words for it.
        case quiet
        /// Nothing at all came from the microphone: it is muted, or something else has it.
        case nothing
    }

    /// Below this nobody spoke.
    static let silence: Float = -50
    /// No signal at all. The quietest room is well over it, while a recorder given nothing reads −120 or −160.
    static let noSignal: Float = -110
    /// How long no signal may come before the microphone is taken for muted, in seconds: a recorder reads the same
    /// until its first measurement, and a wireless microphone may take a moment to start.
    static let mutedAfter: TimeInterval = 1.5
    /// When the person is told while they still speak: later, as a microphone that starts slowly is no fault.
    static let tellAfter: TimeInterval = 4

    /// The loudest so far; none until it was measured.
    private var loudest: Float?

    public init() {}

    public mutating func measured(_ level: Float) {
        loudest = max(loudest ?? level, level)
    }

    /// What `seconds` of recording held.
    public func held(after seconds: TimeInterval) -> Held {
        guard let loudest else { return .sound }
        if loudest > Self.noSignal { return loudest < Self.silence ? .quiet : .sound }
        return seconds >= Self.mutedAfter ? .nothing : .sound
    }

    /// Whether to say, `seconds` into the recording, that nothing comes from the microphone.
    public func tellsMuted(after seconds: TimeInterval) -> Bool {
        seconds >= Self.tellAfter && held(after: seconds) == .nothing
    }
}
