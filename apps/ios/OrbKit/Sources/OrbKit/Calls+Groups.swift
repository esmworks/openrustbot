import Foundation

/// Group chats, the folders and team spaces bots are kept in, and what the list does to a bot.
extension Api {
    // MARK: A group chat

    public func createGroupChat(_ new: CreateGroupChat) async throws -> Chat {
        try await call("POST", "/api/group-chats", body: new)
    }

    /// Sets who is in a group chat the person made: the bots and the other people, as the whole list.
    public func setGroupMembers(chat: String, _ set: SetGroupMembers) async throws -> Chat {
        try await call("PUT", "/api/chats/\(chat)/members", body: set)
    }

    /// Which of the person's connections the chat's bots may use while others are in it, as the whole list.
    public func setGroupConnections(chat: String, _ connections: [String]) async throws -> Chat {
        try await call("PUT", "/api/chats/\(chat)/connections", body: SetGroupConnections(connections: connections))
    }

    // MARK: Folders and spaces

    /// A new team space, or with no kind a folder.
    public func newGroup(_ name: String, kind: SpaceKind) async throws -> Group {
        try await call("POST", "/api/groups", body: EditGroup(name: name, kind: kind))
    }

    public func editGroup(_ group: String, _ change: EditGroup) async throws -> Group {
        try await call("PATCH", "/api/groups/\(group)", body: change)
    }

    /// Removes a folder or space; its bots stay, back with their owners' own.
    public func deleteGroup(_ group: String) async throws {
        _ = try await raw("DELETE", "/api/groups/\(group)", body: nil)
    }

    public func setSpaceMembers(_ space: String, _ people: [String]) async throws -> Group {
        try await call("PUT", "/api/groups/\(space)/members", body: SetSpaceMembers(people: people))
    }

    /// Joins a space, or asks to.
    public func joinSpace(_ space: String) async throws -> JoinState {
        let joined: Joined = try await call("POST", "/api/groups/\(space)/join", body: Optional<EditGroup>.none)
        return joined.state
    }

    /// Leaves a space, or takes back the request to join it.
    public func leaveSpace(_ space: String) async throws {
        _ = try await raw("POST", "/api/groups/\(space)/leave", body: nil)
    }

    /// Lets a person who asked into the space, or turns them down.
    public func answerSpaceRequest(_ space: String, person: String, allow: Bool) async throws {
        _ = try await raw("POST", "/api/groups/\(space)/requests/\(person)", body: try JSONEncoder().encode(AnswerSpaceRequest(allow: allow)))
    }

    // MARK: A bot in the list

    /// Deletes an archived bot for good, with all it had.
    public func deleteBot(_ bot: String) async throws {
        _ = try await raw("DELETE", "/api/bots/\(bot)", body: nil)
    }

    /// Deletes a bot's chats except its main one, and says which went.
    public func deleteOtherChats(bot: String) async throws -> [String] {
        let gone: DeletedChats = try await call("DELETE", "/api/bots/\(bot)/chats", body: Optional<EditGroup>.none)
        return gone.chats
    }
}
