import Testing
@testable import OrbKit

@Suite struct NoteSoundTests {
    private func sound(_ levels: Float...) -> NoteSound {
        var sound = NoteSound()
        for level in levels { sound.measured(level) }
        return sound
    }

    @Test func aMicrophoneThatGivesNothingForAWhileIsMuted() {
        for level: Float in [-160, -120] {
            #expect(sound(level).held(after: 2) == .nothing)
            // It reads the same before its first measurement, so a short note is not judged by it.
            #expect(sound(level).held(after: 0.8) == .sound)
        }
        #expect(sound(-160, -20).held(after: 20) == .sound)
        #expect(sound(-160, -70).held(after: 20) == .quiet)
    }

    @Test func aNoteNeverMeasuredIsSent() {
        #expect(NoteSound().held(after: 20) == .sound)
    }

    @Test func thePersonIsToldWhileTheyStillSpeak() {
        #expect(!sound(-160).tellsMuted(after: 2))
        #expect(sound(-160).tellsMuted(after: 4))
        #expect(!sound(-70).tellsMuted(after: 60))
        #expect(!NoteSound().tellsMuted(after: 60))
    }
}
