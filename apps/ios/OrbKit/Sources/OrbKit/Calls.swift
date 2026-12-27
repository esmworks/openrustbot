import Foundation

/// The HTTP commands of the pages beyond the chats: the day's summary, the board, search, the vault, the server's
/// settings, models, and making bots.
extension Api {
    /// What happened since `since` (milliseconds), by default the last day: the questions waiting, what each bot did,
    /// the routines that ran.
    public func today(since: Int64? = nil) async throws -> Today {
        // The zone is where the person is: the server reminds them within the hours of their own day.
        var query = [URLQueryItem(name: "tz", value: TimeZone.current.identifier)]
        if let since { query.append(URLQueryItem(name: "since", value: String(since))) }
        return try await get("/api/today", query: query)
    }

    /// Closes one of the person's loose ends: seen to, or no longer standing.
    public func looseEndDone(_ id: String) async throws {
        _ = try await raw("POST", "/api/loose-ends/\(id)/done", body: nil)
    }

    /// Puts one of the person's loose ends off to their next morning.
    public func putOffLooseEnd(_ id: String) async throws {
        _ = try await raw("POST", "/api/loose-ends/\(id)/later", body: nil)
    }

    /// The person's messages and the bots' answers that hold `text`, the best first.
    public func search(_ text: String, limit: Int = 30) async throws -> [MessageHit] {
        let hits: MessageHits = try await get("/api/search", query: [URLQueryItem(name: "q", value: text), URLQueryItem(name: "limit", value: String(limit))])
        return hits.hits ?? []
    }

    // MARK: The board

    public func tasks() async throws -> [BoardTask] {
        let list: Tasks = try await get("/api/tasks")
        return list.tasks
    }

    public func newTask(_ task: NewTask) async throws -> BoardTask {
        try await call("POST", "/api/tasks", body: task)
    }

    public func editTask(_ id: String, _ change: EditTask) async throws -> BoardTask {
        try await call("PATCH", "/api/tasks/\(id)", body: change)
    }

    public func deleteTask(_ id: String) async throws {
        _ = try await raw("DELETE", "/api/tasks/\(id)", body: nil)
    }

    public func commentTask(_ id: String, text: String) async throws -> BoardTask {
        try await call("POST", "/api/tasks/\(id)/comments", body: NewTaskComment(text: text))
    }

    // MARK: The vault

    public func vaultKeys() async throws -> VaultKeys {
        try await get("/api/vault/keys")
    }

    public func newVaultKey(_ key: NewVaultKey) async throws -> VaultKey {
        try await call("POST", "/api/vault/keys", body: key)
    }

    public func deleteVaultKey(_ id: String) async throws {
        _ = try await raw("DELETE", "/api/vault/keys/\(id)", body: nil)
    }

    public func vaultLogins() async throws -> VaultLogins {
        try await get("/api/vault/logins")
    }

    public func newVaultLogin(_ login: NewVaultLogin) async throws -> VaultLogin {
        try await call("POST", "/api/vault/logins", body: login)
    }

    public func deleteVaultLogin(_ id: String) async throws {
        _ = try await raw("DELETE", "/api/vault/logins/\(id)", body: nil)
    }

    // MARK: The server

    public func serverSettings() async throws -> ServerSettings {
        try await get("/api/settings")
    }

    /// Only the server's owner and admins may change them; anyone else is refused.
    public func editServerSettings(_ change: EditServerSettings) async throws -> ServerSettings {
        try await call("PATCH", "/api/settings", body: change)
    }

    /// The models a bot of `engine` can be given: `claude`, `codex`, or another agent's id. They are read on the added
    /// `account`, or on the server's own sign-in when it is empty.
    public func models(engine: String, account: String = "") async throws -> ModelList {
        // An account's id is a UUID, which needs no escaping. Claude's list is the same for every account.
        try await get("/api/models/\(engine)" + (account.isEmpty || engine == "claude" ? "" : "?account=\(account)"))
    }

    // MARK: Bots and routines

    /// Makes a bot, with its first chat.
    public func createBot(_ bot: CreateBot) async throws -> Created {
        try await call("POST", "/api/bots", body: bot)
    }

    /// A routine's last runs, the newest first.
    public func routineRuns(_ id: String) async throws -> [RoutineRun] {
        let list: RoutineRuns = try await get("/api/routines/\(id)/runs")
        return list.runs
    }

    /// Stops this phone's notices from the server; done when the phone leaves it for another.
    public func forgetPushDevice(_ id: String) async throws {
        _ = try await raw("DELETE", "/api/push/devices/\(id)", body: nil)
    }

    func get<T: Decodable>(_ path: String, query: [URLQueryItem] = []) async throws -> T {
        let data = try await raw("GET", path, body: nil, query: query)
        return try JSONDecoder().decode(T.self, from: data)
    }
}
