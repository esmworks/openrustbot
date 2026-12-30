import Foundation

/// The HTTP commands of a routine's own pages: runs, rehearsals, health, saved versions, copies and the address that
/// starts it from outside.
extension Api {
    /// Runs a routine now with values for its `{{name}}` inputs and words given to it, read as data.
    public func runRoutine(_ id: String, with run: RunRoutine) async throws {
        _ = try await raw("POST", "/api/routines/\(id)/run", body: try JSONEncoder().encode(run))
    }

    /// Runs a routine now and gives the run, which says the chat it writes in.
    public func startRoutine(_ id: String) async throws -> RoutineRun {
        try await call("POST", "/api/routines/\(id)/run", body: Optional<RunRoutine>.none)
    }

    /// Tries a failed run again from the step it stopped at.
    public func retryRoutineRun(_ id: String, run: String) async throws -> RoutineRun {
        try await call("POST", "/api/routines/\(id)/runs/\(run)/retry", body: Optional<RunRoutine>.none)
    }

    /// A copy of the routine, off, so a variant can be tried without touching what runs.
    public func copyRoutine(_ id: String) async throws -> Routine {
        try await call("POST", "/api/routines/\(id)/copy", body: Optional<RunRoutine>.none)
    }

    /// How its runs of the last 30 days went, and what they show could be mended.
    public func routineHealth(_ id: String) async throws -> RoutineHealth {
        try await get("/api/routines/\(id)/health")
    }

    /// Closes an open alert the routine keeps: seen to, or one of a kind the person wants none of.
    public func closeAlert(routine: String, _ close: CloseAlert) async throws {
        _ = try await raw("POST", "/api/routines/\(routine)/alerts/close", body: try JSONEncoder().encode(close))
    }

    /// Puts an open alert a routine keeps off to the person's next morning.
    public func putOffAlert(routine: String, _ off: PutOffAlert) async throws {
        _ = try await raw("POST", "/api/routines/\(routine)/alerts/later", body: try JSONEncoder().encode(off))
    }

    /// The person's routines that need a look, the most pressing first.
    public func routinesHealth() async throws -> [RoutineAttention] {
        let list: RoutinesHealth = try await get("/api/routines/health")
        return list.routines ?? []
    }

    /// Hides a finding for 30 days, or mends it where that is plain; the health as it is after.
    public func actOnFinding(_ id: String, _ action: FindingAction) async throws -> RoutineHealth {
        try await call("POST", "/api/routines/\(id)/findings", body: action)
    }

    /// Its saved versions, the newest first.
    public func routineVersions(_ id: String) async throws -> [RoutineVersion] {
        let list: RoutineVersions = try await get("/api/routines/\(id)/versions")
        return list.versions
    }

    /// Its rehearsals and advice, the newest first.
    public func routineTrials(_ id: String) async throws -> [RoutineTrial] {
        let list: RoutineTrials = try await get("/api/routines/\(id)/trials")
        return list.trials
    }

    public func startRoutineTrial(_ id: String, _ trial: StartTrial) async throws -> RoutineTrial {
        try await call("POST", "/api/routines/\(id)/trials", body: trial)
    }

    /// Gives the routine an address that starts it from outside, or a new one in place of the old.
    public func newRoutineWebhook(_ id: String) async throws -> Routine {
        try await call("POST", "/api/routines/\(id)/webhook", body: Optional<RunRoutine>.none)
    }

    public func dropRoutineWebhook(_ id: String) async throws -> Routine {
        try await call("DELETE", "/api/routines/\(id)/webhook", body: Optional<RunRoutine>.none)
    }

    /// The full address a webhook's sender posts to.
    public func routineHookAddress(_ id: String, token: String) async throws -> URL {
        try await route.resolve().base.appending(path: "/api/hooks/routines/\(id)/\(token)")
    }
}

/// The person's routines together: every one off at once and back, the days ahead, and the calendar address; and what
/// a waiting run and a routine's WhatsApp numbers are told.
extension Api {
    /// Turns off every routine that is on and gives their ids. The server remembers them, so they can be put back
    /// later and from another device.
    public func pauseAllRoutines() async throws -> [String] {
        try await call("POST", "/api/routines/pause-all", body: Optional<RunRoutine>.none)
    }

    /// The routines "Pause all" turned off and that are still off.
    public func pausedRoutines() async throws -> [String] {
        try await get("/api/routines/paused")
    }

    /// Turns on the routines named, or with none named every one "Pause all" turned off; the ids that came on.
    public func resumeRoutines(_ ids: [String] = []) async throws -> [String] {
        try await call("POST", "/api/routines/resume", body: ids)
    }

    public func upcomingRuns(days: Int) async throws -> UpcomingRuns {
        try await get("/api/routines/upcoming", query: [URLQueryItem(name: "days", value: String(days))])
    }

    /// Answers the run that waits: yes lets it go on, no stops it, and words send its bot step back to do it again.
    public func answerRun(_ routine: String, _ answer: AnswerRun) async throws {
        _ = try await raw("POST", "/api/routines/\(routine)/waiting", body: try JSONEncoder().encode(answer))
    }

    /// The path a calendar app subscribes to for the coming runs; none until one is made.
    public func routineFeed() async throws -> String? {
        let feed: RoutineFeed = try await get("/api/routine-feed")
        return feed.path
    }

    /// Makes the calendar path, or a new one in place of the old.
    public func newRoutineFeed() async throws -> String? {
        let feed: RoutineFeed = try await call("POST", "/api/routine-feed", body: Optional<RunRoutine>.none)
        return feed.path
    }

    public func dropRoutineFeed() async throws {
        _ = try await raw("DELETE", "/api/routine-feed", body: nil)
    }

    /// A path of the server as a full address, for a program outside this app.
    public func address(of path: String) async throws -> String {
        var base = try await route.resolve().base.absoluteString
        while base.hasSuffix("/") { base.removeLast() }
        return base + path
    }

    /// The WhatsApp numbers the routine's runs write to without waiting for the person.
    public func routineRecipients(_ id: String) async throws -> WhatsAppRecipients {
        try await get("/api/routines/\(id)/whatsapp-recipients")
    }

    public func setRoutineRecipients(_ id: String, _ list: WhatsAppRecipients) async throws -> WhatsAppRecipients {
        try await call("PUT", "/api/routines/\(id)/whatsapp-recipients", body: list)
    }
}
