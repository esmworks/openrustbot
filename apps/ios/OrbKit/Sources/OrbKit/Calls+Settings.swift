import Foundation

/// The settings that belong to the person, not the server: how their bots keep notes and how their voice is turned
/// into words. The server's own settings are in `Calls.swift`.
extension Api {
    public func memorySettings() async throws -> MemorySettings {
        try await get("/api/memory")
    }

    /// Only what is given changes; the server answers a model it cannot use with its own words.
    public func editMemorySettings(_ change: EditMemorySettings) async throws -> MemorySettings {
        try await call("PATCH", "/api/memory", body: change)
    }

    public func voiceSettings() async throws -> VoiceSettings {
        try await get("/api/voice")
    }

    public func editVoiceSettings(_ change: EditVoiceSettings) async throws -> VoiceSettings {
        try await call("PATCH", "/api/voice", body: change)
    }
}

/// What the person tells their bots about themselves, and what they and their bots have spent.
extension Api {
    public func profile() async throws -> MyProfile {
        try await get("/api/profile")
    }

    public func editProfile(_ change: EditProfile) async throws -> MyProfile {
        try await call("PUT", "/api/profile", body: change)
    }

    /// The spending of the last `days` (7, 30 or 90): everyone's for the server's owner and admins, the person's own
    /// otherwise, as `everyone` says.
    public func usage(days: UInt32) async throws -> UsageReport {
        try await get("/api/usage", query: [URLQueryItem(name: "days", value: String(days))])
    }
}

/// What the person's bots learned, and taking a change of it back.
extension Api {
    public func learned() async throws -> Learned {
        try await get("/api/learned")
    }

    public func restoreNoteChange(_ change: String) async throws {
        _ = try await raw("POST", "/api/notes/history/\(change)/restore", body: nil)
    }

    public func restoreSkillChange(bot: String, name: String, change: String) async throws {
        _ = try await raw("POST", "/api/bots/\(bot)/skills/\(name)/restore", body: JSONEncoder().encode(RestoreSkill(change: change)))
    }

    /// The right answer to what a bot asked, which it reads as a note from then on.
    public func answerMemoryFlag(_ flag: String, _ text: String) async throws {
        _ = try await raw("POST", "/api/memory-flags/\(flag)/answer", body: JSONEncoder().encode(AnswerMemoryFlag(text: text)))
    }

    public func dismissMemoryFlag(_ flag: String) async throws {
        _ = try await raw("POST", "/api/memory-flags/\(flag)/dismiss", body: nil)
    }
}

/// The other models the server calls, the person's picture, and what a notice's test and a sheet of the spending give.
extension Api {
    public func mediaSettings() async throws -> MediaSettings {
        try await get("/api/media")
    }

    public func editMediaSettings(_ change: EditMediaSettings) async throws -> MediaSettings {
        try await call("PATCH", "/api/media", body: change)
    }

    /// The models the person's key for a provider can use.
    public func providerModels(_ provider: String) async throws -> ModelList {
        try await get("/api/providers/\(provider)/models")
    }

    public func profilePhoto() async throws -> String? {
        let kept: ProfilePhoto = try await get("/api/profile/photo")
        return kept.photo
    }

    /// Keeps a picture (a data URL) as the person's, or takes it away.
    public func setProfilePhoto(_ photo: String?) async throws -> MyProfile {
        try await call("PUT", "/api/profile/photo", body: ProfilePhoto(photo: photo))
    }

    /// The days' spending as a sheet's text.
    public func usageCsv(days: UInt32) async throws -> Data {
        try await raw("GET", "/api/usage/csv", body: nil, query: [URLQueryItem(name: "days", value: String(days))])
    }

    /// Sends a notice to every phone that gets them, and gives how many it went to.
    public func testPush() async throws -> Int {
        struct Went: Decodable { let sent: Int? }
        let data = try await raw("POST", "/api/push/test", body: nil)
        return try JSONDecoder().decode(Went.self, from: data).sent ?? 0
    }

    public func setPushLevel(_ device: String, _ level: PushLevel) async throws {
        _ = try await raw("PATCH", "/api/push/devices/\(device)", body: JSONEncoder().encode(EditPushDevice(level: level)))
    }
}
