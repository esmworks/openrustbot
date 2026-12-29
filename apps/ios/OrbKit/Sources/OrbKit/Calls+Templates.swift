import Foundation

/// Whole teams of bots, made at once from a file.
extension Api {
    /// The person's own teams and the ready-made ones, in the app's language.
    public func teams() async throws -> [TemplateEntry] {
        let all: Templates = try await get("/api/templates")
        return all.templates
    }

    /// Makes the team. Sent again with the same `run`, it goes on with the team that was begun.
    public func makeTeam(_ id: String, run: String, answers: [TemplateAnswer]) async throws -> TemplateMade {
        try await call("POST", "/api/templates/\(id)/instantiate", body: UseTemplate(run: run, params: answers, timezone: TimeZone.current.identifier))
    }
}
