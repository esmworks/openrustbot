import Foundation

/// What the person does to a chat or to one saved message beyond reading and writing.
extension Api {
    // MARK: A chat

    /// Deletes one of the person's own chats with all it holds; for a group chat someone else made, leaves it.
    public func deleteChat(_ chat: String) async throws {
        _ = try await raw("DELETE", "/api/chats/\(chat)", body: nil)
    }

    /// Starts the chat's bot session over: the messages stay, the bot reads only what follows.
    public func startOver(chat: String) async throws {
        _ = try await raw("POST", "/api/chats/\(chat)/fresh", body: nil)
    }

    /// The message the person is likely to send next, written by a small model; none when no next one is clear.
    public func nextMessage(chat: String) async throws -> String? {
        let next: NextMessage = try await call("POST", "/api/chats/\(chat)/next", body: Optional<EditChat>.none)
        return next.text
    }

    // MARK: A message

    /// Takes back the person's message and everything after it, and gives its words back.
    public func rewind(message: String) async throws -> Rewound {
        try await call("POST", "/api/messages/\(message)/rewind", body: Optional<EditChat>.none)
    }

    /// A new chat holding the chat up to and including this message.
    public func fork(message: String) async throws -> Chat {
        try await call("POST", "/api/messages/\(message)/fork", body: Optional<EditChat>.none)
    }

    /// Has the bot read a waiting message now: the turn it waits behind stops, and the next one answers it.
    public func sendNow(message: String) async throws {
        _ = try await raw("POST", "/api/messages/\(message)/now", body: nil)
    }

    /// Asks the bot to propose the steps its answer took as a skill.
    public func saveAsSkill(message: String) async throws {
        _ = try await raw("POST", "/api/messages/\(message)/skill", body: nil)
    }

    /// What a link leads to, read by the server from the page's head.
    public func linkPreview(_ link: String) async throws -> LinkPreview {
        try await get("/api/link-preview", query: [URLQueryItem(name: "url", value: link)])
    }

    /// `text` read aloud by the person's text-to-speech model, as MP3.
    public func speak(_ text: String) async throws -> Data {
        try await raw("POST", "/api/speech", body: try JSONEncoder().encode(Speak(text: text)))
    }
}
