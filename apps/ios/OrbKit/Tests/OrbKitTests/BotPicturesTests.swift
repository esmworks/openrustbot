import Foundation
import Synchronization
import Testing
@testable import OrbKit

@MainActor
struct BotPicturesTests {
    /// What a fake server was asked for, and what it answers.
    final class Server: Sendable {
        let asked = Mutex<[String]>([])
        let answer: @Sendable (String) throws -> Data?
        init(_ answer: @escaping @Sendable (String) throws -> Data?) { self.answer = answer }
        func fetch(_ hash: String) async throws -> Data? {
            asked.withLock { $0.append(hash) }
            return try answer(hash)
        }
    }

    struct Unreachable: Error {}

    @Test func onlyAWellFormedNameIsAPicture() {
        #expect(pictureHash("picture:0123456789abcdef") == "0123456789abcdef")
        #expect(pictureHash("  picture:0123456789ABCDEF\n") == "0123456789ABCDEF")
        for other in ["picture:", "picture:0123", "picture:0123456789abcdeg", "picture:../../api/state0", "object:cat", "🙂", "data:image/png;base64,AA==", ""] {
            #expect(pictureHash(other) == nil, "\(other)")
        }
        #expect(pictureHash(nil) == nil)
    }

    @Test func dataURLsReadBack() {
        let bytes = Data([0x89, 0x50, 0x4E, 0x47])
        #expect(dataURLBytes(pngDataURL(bytes)) == bytes)
        #expect(dataURLBytes("not a url") == nil)
    }

    @Test func aPictureIsFetchedOnceAndKept() async {
        let png = Data([1, 2, 3])
        let server = Server { _ in png }
        let pictures = BotPictures(fetch: server.fetch)
        let avatar = "picture:00112233445566ff"
        #expect(pictures.picture(avatar) == nil)
        async let first: Void = pictures.load(avatar)
        async let second: Void = pictures.load(avatar)
        _ = await (first, second)
        await pictures.load(avatar)
        #expect(pictures.picture(avatar) == png)
        #expect(server.asked.withLock { $0 } == ["00112233445566ff"])
    }

    @Test func aMissingPictureIsNotAskedForAgain() async {
        let server = Server { _ in nil }
        let pictures = BotPictures(fetch: server.fetch)
        let avatar = "picture:aaaaaaaaaaaaaaaa"
        await pictures.load(avatar)
        await pictures.load(avatar)
        #expect(pictures.picture(avatar) == nil)
        #expect(server.asked.withLock { $0.count } == 1)
    }

    @Test func anUnreachableServerIsAskedAgain() async {
        let server = Server { _ in throw Unreachable() }
        let pictures = BotPictures(fetch: server.fetch)
        let avatar = "picture:bbbbbbbbbbbbbbbb"
        await pictures.load(avatar)
        await pictures.load(avatar)
        #expect(pictures.picture(avatar) == nil)
        #expect(server.asked.withLock { $0.count } == 2)
    }

    @Test func aFaceLeavingDoesNotStopItsPicture() async {
        let png = Data([4, 5, 6])
        let asked = Mutex(0)
        let pictures = BotPictures { _ in
            asked.withLock { $0 += 1 }
            // A request still on its way when the face that asked for it is gone.
            try await Task.sleep(for: .milliseconds(50))
            return png
        }
        let avatar = "picture:dddddddddddddddd"
        let face = Task { await pictures.load(avatar) }
        await Task.yield()
        face.cancel()
        await face.value
        #expect(pictures.picture(avatar) == png)
        await pictures.load(avatar)
        #expect(asked.withLock { $0 } == 1)
    }

    @Test func theFacesAskAgainOnlyAfterAFailure() async {
        let reachable = Mutex(false)
        let server = Server { _ in
            guard reachable.withLock({ $0 }) else { throw Unreachable() }
            return Data([8])
        }
        let pictures = BotPictures(fetch: server.fetch)
        pictures.retry()
        #expect(pictures.round == 0)
        let avatar = "picture:eeeeeeeeeeeeeeee"
        await pictures.load(avatar)
        reachable.withLock { $0 = true }
        pictures.retry()
        #expect(pictures.round == 1)
        await pictures.load(avatar)
        #expect(pictures.picture(avatar) == Data([8]))
        pictures.retry()
        #expect(pictures.round == 1)
    }

    @Test func otherFacesAreNeverFetched() async {
        let server = Server { _ in Data([9]) }
        let pictures = BotPictures(fetch: server.fetch)
        for avatar in ["object:cat", "🙂", "picture:short"] { await pictures.load(avatar) }
        #expect(server.asked.withLock { $0.isEmpty })
    }

    @Test func aPictureGivenHereShowsWithoutAFetch() async {
        let server = Server { _ in Data([9]) }
        let pictures = BotPictures(fetch: server.fetch)
        let avatar = "picture:cccccccccccccccc"
        pictures.keep(avatar, Data([7]))
        await pictures.load(avatar)
        #expect(pictures.picture(avatar) == Data([7]))
        #expect(server.asked.withLock { $0.isEmpty })
    }
}
