import Foundation

/// What went wrong on the server and in its apps, and the check of the server's own data.
extension Api {
    /// A failed answer as a report of it would read.
    public func turnReport(message: String) async throws -> TurnReport {
        try await get("/api/messages/\(message)/report")
    }

    /// Passes on exactly the words the owner read.
    public func sendReport(_ text: String) async throws {
        _ = try await raw("POST", "/api/problems/report", body: JSONEncoder().encode(ProblemReport(text: text)))
    }

    /// For the server's owner only.
    public func problems() async throws -> Problems {
        try await get("/api/problems")
    }

    /// Takes one problem away, or all of them.
    public func clearProblems(_ id: Int64? = nil) async throws -> Problems {
        try await call("DELETE", id.map { "/api/problems/\($0)" } ?? "/api/problems", body: Optional<ProblemSwitch>.none)
    }

    public func muteProblem(_ id: Int64, _ on: Bool) async throws -> Problems {
        try await call("PUT", "/api/problems/\(id)/muted", body: ProblemSwitch(on: on))
    }

    public func tellProblems(_ on: Bool) async throws -> Problems {
        try await call("PUT", "/api/problems/tells", body: ProblemSwitch(on: on))
    }

    public func doctor() async throws -> DoctorReport {
        try await get("/api/doctor")
    }

    public func repair(_ checks: [String]) async throws -> DoctorReport {
        try await call("POST", "/api/doctor/repair", body: DoctorRepair(checks: checks))
    }
}

extension Problem {
    /// Whether it is worth looking at: a warning, trouble outside the server and what was silenced are not.
    public var matters: Bool { muted != true && outside != true && level != .warning }
}
