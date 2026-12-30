import Foundation

/// The commands of a bot's page about what it keeps: its library, the rows of its tables, what is asked of its guests'
/// conversations and the steps that need two people.
extension Api {
    // MARK: Library

    /// The files and pages of the person's chats with the bot, the newest first.
    public func library(bot: String) async throws -> Library {
        try await get("/api/bots/\(bot)/library")
    }

    /// One change to the person's folders of the library; the answer is the library again.
    public func changeLibraryFolders(bot: String, _ change: LibraryFolderChange) async throws -> Library {
        try await call("POST", "/api/bots/\(bot)/library/folders", body: change)
    }

    /// A file of the bot's folder that its library lists, by its path there.
    public func libraryFile(bot: String, path: String) async throws -> Data {
        try await raw("GET", "/api/bots/\(bot)/library/file", body: nil, query: [URLQueryItem(name: "path", value: path)])
    }

    /// Where a page opens, by its link on the server.
    public func pageURL(link: String) async throws -> URL {
        let endpoint = try await route.resolve()
        return URL(string: link, relativeTo: endpoint.base)?.absoluteURL ?? endpoint.base.appending(path: link)
    }

    // MARK: Table rows

    /// Adds a row, its cells in the order of the columns; an empty one is left out.
    public func addRow(table: String, _ cells: [String]) async throws -> String {
        let added: RowAdded = try await call("POST", "/api/tables/\(table)/rows", body: RowCells(cells: cells))
        return added.id
    }

    /// Writes a row's cells anew; an empty one empties its cell.
    public func updateRow(table: String, row: String, _ cells: [String]) async throws {
        _ = try await raw("PATCH", "/api/tables/\(table)/rows/\(row)", body: try JSONEncoder().encode(RowCells(cells: cells)))
    }

    public func deleteRow(table: String, row: String) async throws {
        _ = try await raw("DELETE", "/api/tables/\(table)/rows/\(row)", body: nil)
    }

    /// The whole table as CSV, the oldest row first.
    public func tableCsv(_ table: String) async throws -> Data {
        try await raw("GET", "/api/tables/\(table)/csv", body: nil)
    }

    // MARK: Guests' conversations

    /// What is asked of each conversation a guest has with the bot.
    public func review(bot: String) async throws -> BotReview {
        try await get("/api/bots/\(bot)/review")
    }

    /// Asks this instead; the server gives new questions and fields their ids.
    public func setReview(bot: String, _ asked: BotReview) async throws -> BotReview {
        try await call("PUT", "/api/bots/\(bot)/review", body: asked)
    }

    /// The latest looks at guests' conversations.
    public func conversationReviews(bot: String) async throws -> [ConversationReview] {
        let list: ConversationReviews = try await get("/api/bots/\(bot)/reviews")
        return list.reviews
    }

    public func conversationReviewsCsv(bot: String) async throws -> Data {
        try await raw("GET", "/api/bots/\(bot)/reviews/csv", body: nil)
    }

    // MARK: Steps that need two people

    public func secondRules(bot: String) async throws -> SecondRules {
        try await get("/api/bots/\(bot)/second-rules")
    }

    public func setSecondRules(bot: String, _ rules: [String]) async throws -> SecondRules {
        try await call("PUT", "/api/bots/\(bot)/second-rules", body: PutSecondRules(rules: rules))
    }

    // MARK: Picture

    /// Draws a picture from a description with the person's own key for a service that makes them; a `data:` URL.
    public func drawBotPicture(_ description: String) async throws -> String {
        let drawn: BotPicture = try await call("POST", "/api/bot-pictures/draw", body: DrawBotPicture(description: description))
        return drawn.picture ?? ""
    }

    // MARK: Skills for new bots, team files

    /// The skills each new bot of the person's is given.
    public func newBotSkills() async throws -> [NewBotSkill] {
        try await get("/api/new-bot-skills")
    }

    /// Gives every new bot the skill `name` as `from` has it, or with none stops giving it.
    public func giveNewBots(_ name: String, from: String?) async throws {
        if let from {
            _ = try await raw("PUT", "/api/new-bot-skills/\(name)", body: try JSONEncoder().encode(GiveNewBots(bot: from)))
        } else {
            _ = try await raw("DELETE", "/api/new-bot-skills/\(name)", body: nil)
        }
    }

    /// Some of the person's bots as a team file, to make the same team again or on another server.
    public func exportTeam(_ team: ExportTemplate) async throws -> ExportedTemplate {
        try await call("POST", "/api/templates/export", body: team)
    }

    /// Keeps a team read from a file among the person's own.
    public func keepTeam(_ file: Data) async throws -> TemplateEntry {
        try JSONDecoder().decode(TemplateEntry.self, from: try await raw("POST", "/api/templates", body: file))
    }

    public func forgetTeam(_ id: String) async throws {
        _ = try await raw("DELETE", "/api/templates/\(id)", body: nil)
    }
}
