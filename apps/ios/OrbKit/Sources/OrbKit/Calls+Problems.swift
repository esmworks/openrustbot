import Foundation

/// Reporting what went wrong to those who make OpenRustBot, for the server's owner.
extension Api {
    /// A failed answer as a report of it would read.
    public func turnReport(message: String) async throws -> TurnReport {
        try await get("/api/messages/\(message)/report")
    }

    /// Passes on exactly the words the owner read.
    public func sendReport(_ text: String) async throws {
        _ = try await raw("POST", "/api/problems/report", body: JSONEncoder().encode(ProblemReport(text: text)))
    }
}
