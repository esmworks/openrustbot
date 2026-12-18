import Foundation
import Observation

/// What a bot's avatar starts with when it names a picture the server keeps.
public let pictureAvatarPrefix = "picture:"

/// The name of the picture a bot's avatar names (`picture:<16 hex>`), or nil for any other face. Only a well-formed
/// name is fetched, so an avatar written by hand never becomes a path on the server.
public func pictureHash(_ avatar: String?) -> String? {
    guard let own = avatar?.trimmingCharacters(in: .whitespacesAndNewlines), own.hasPrefix(pictureAvatarPrefix) else { return nil }
    let hash = own.dropFirst(pictureAvatarPrefix.count)
    guard hash.count == 16, hash.allSatisfy(\.isHexDigit) else { return nil }
    return String(hash)
}

/// The bytes a base64 `data:` URL carries.
public func dataURLBytes(_ url: String) -> Data? {
    guard url.hasPrefix("data:"), let comma = url.firstIndex(of: ",") else { return nil }
    return Data(base64Encoded: String(url[url.index(after: comma)...]))
}

/// A `data:image/png;base64,` URL of these bytes, as the server takes a picture.
public func pngDataURL(_ png: Data) -> String {
    "data:image/png;base64,\(png.base64EncodedString())"
}

extension Api {
    /// The picture a `picture:` avatar names, as PNG bytes; nil when the server keeps no picture by that name.
    public func botPicture(_ hash: String) async throws -> Data? {
        do {
            let reply: BotPicture = try await get("/api/bot-pictures/\(hash)")
            return reply.picture.flatMap(dataURLBytes)
        } catch let error as ServerError where error.status == 404 {
            return nil
        }
    }

    /// Gives the bot a picture as its face; the server keeps it once and answers with the bot, its avatar naming it.
    public func setBotPicture(_ bot: String, dataURL: String) async throws -> Bot {
        try await call("PUT", "/api/bots/\(bot)/picture", body: BotPicture(picture: dataURL))
    }
}

/// The pictures bots' faces name, fetched the first time one is drawn and kept for the rest of the run. A new picture
/// has a new name, so a kept one never goes stale; one server's pictures are kept apart from another's.
@MainActor @Observable
public final class BotPictures {
    enum Kept {
        case fetching
        case ready(Data)
        /// The server keeps no picture by this name; the face stays its initial.
        case missing
    }

    private var kept: [String: Kept] = [:]
    /// Grows each time the server is reached again after a picture could not be fetched, so the faces on screen ask
    /// for theirs again rather than waiting to be shown anew.
    public private(set) var round = 0
    @ObservationIgnored private var failed = false
    @ObservationIgnored private let fetch: @Sendable (String) async throws -> Data?

    /// `fetch` gives a picture's bytes by its name, or nil when the server keeps none by it.
    public init(fetch: @escaping @Sendable (String) async throws -> Data?) {
        self.fetch = fetch
    }

    public convenience init(api: Api) {
        self.init { hash in try await api.botPicture(hash) }
    }

    /// The picture an avatar names, once it is here.
    public func picture(_ avatar: String) -> Data? {
        if case .ready(let data) = kept[key(avatar)] { return data }
        return nil
    }

    /// Fetches the picture an avatar names, unless it is here, on its way or known to be missing. One that could not
    /// be reached is asked for again the next time a face shows it.
    public func load(_ avatar: String) async {
        guard let hash = pictureHash(avatar) else { return }
        let key = key(avatar)
        guard kept[key] == nil else { return }
        kept[key] = .fetching
        // Fetched apart from the face that asked: that face leaving the screen cancels its own work, and every other
        // face naming the picture waits on this fetch.
        let fetch = fetch
        let fetching = Task { try await fetch(hash) }
        do {
            kept[key] = try await fetching.value.map(Kept.ready) ?? .missing
        } catch {
            kept[key] = nil
            failed = true
        }
    }

    /// The server answers again: the pictures that could not be fetched are asked for again by the faces showing them.
    public func retry() {
        guard failed else { return }
        failed = false
        round += 1
    }

    /// A picture this phone has just given a bot, kept under the avatar the server named it by, so it shows without
    /// being fetched back.
    public func keep(_ avatar: String, _ png: Data) {
        guard pictureHash(avatar) != nil else { return }
        kept[key(avatar)] = .ready(png)
    }

    private func key(_ avatar: String) -> String { avatar.trimmingCharacters(in: .whitespacesAndNewlines) }
}
