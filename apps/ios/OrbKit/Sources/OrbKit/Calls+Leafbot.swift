import Foundation

/// The import of a backup of the earlier Leaf Bot app.
extension Api {
    /// Sends the backup, for `startLeafbotImport` to name.
    public func sendLeafbot(_ backup: Data) async throws -> LeafbotUpload {
        let data = try await raw("PUT", "api/import/leafbot/file", body: backup, contentType: "application/octet-stream")
        return try JSONDecoder().decode(LeafbotUpload.self, from: data)
    }

    public func startLeafbotImport(_ start: StartLeafbotImport) async throws {
        _ = try await raw("POST", "api/import/leafbot", body: JSONEncoder().encode(start))
    }

    /// The import that runs, or the last one.
    public func leafbotImport() async throws -> LeafbotImport { try await get("api/import/leafbot") }
}
