import Foundation

/// The commands of the day page beyond the day itself, and the meetings whose minutes a bot writes.
extension Api {
    // MARK: The day

    /// A promise a bot made for the person was kept.
    public func promiseDone(_ id: String) async throws {
        _ = try await raw("POST", "/api/promises/\(id)/done", body: nil)
    }

    /// The person does not want a routine for these words on this bot: the day stops offering it.
    public func declineRoutineIdea(bot: String, text: String) async throws {
        _ = try await raw("POST", "/api/today/routine-ideas/decline", body: try JSONEncoder().encode(DeclineRoutineIdea(bot: bot, text: text)))
    }

    /// Lets a step of someone else's bot through as its second yes, or refuses it.
    public func answerSecond(_ id: String, allow: Bool) async throws {
        _ = try await raw("POST", "/api/second-yes/\(id)", body: try JSONEncoder().encode(SecondAnswer(allow: allow)))
    }

    // MARK: Meetings

    /// The person's meetings without their transcripts, the latest first.
    public func meetings() async throws -> [Meeting] {
        let list: Meetings = try await get("/api/meetings")
        return list.meetings
    }

    /// One meeting with its transcript.
    public func meeting(_ id: String) async throws -> Meeting {
        try await get("/api/meetings/\(id)")
    }

    /// A transcript handed to a bot, which begins to write its minutes.
    public func newMeeting(_ meeting: NewMeeting) async throws -> Meeting {
        try await call("POST", "/api/meetings", body: meeting)
    }

    public func deleteMeeting(_ id: String) async throws {
        _ = try await raw("DELETE", "/api/meetings/\(id)", body: nil)
    }

    /// Has the minutes written again from the same transcript.
    public func rewriteMinutes(_ id: String) async throws -> Meeting {
        try await call("POST", "/api/meetings/\(id)/minutes", body: Optional<NewMeeting>.none)
    }

    /// Puts action items on the board as tasks, by their places; none puts every one that is not there yet.
    public func meetingTasks(_ id: String, actions: [UInt32] = []) async throws -> Meeting {
        try await call("POST", "/api/meetings/\(id)/tasks", body: MeetingTasks(actions: actions))
    }
}
