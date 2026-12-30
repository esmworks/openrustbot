import Testing
@testable import OrbKit

@Suite struct LibraryShelfTests {
    func folder(_ id: String, _ parent: String? = nil) -> LibraryFolder { LibraryFolder(id: id, name: id.uppercased(), parent: parent) }

    func file(_ id: String, _ name: String, mime: String = "text/plain", kind: LibraryKind = .file) -> LibraryItem {
        LibraryItem(kind: kind, name: name, byBot: true, at: 0, file: FileInfo(id: id, name: name, mime: mime, size: 1))
    }

    @Test func aFolderCannotGoIntoItselfOrTooDeep() {
        let shelf = LibraryShelf(Library(items: [], folders: [folder("a"), folder("b", "a"), folder("c", "b"), folder("d", "c"), folder("e", "d"), folder("x")]))
        #expect(shelf.places(for: .folder("a")).map(\.folder) == [nil], "five levels already: only the top")
        #expect(shelf.places(for: .folder("b")).map(\.folder) == [nil, "a", "x"], "four levels: under a top folder")
        #expect(!shelf.places(for: .folder("x")).contains { $0.folder == "e" }, "it would be a sixth level")
        #expect(shelf.places(for: .item("k")).contains { $0.path == ["A", "B", "C"] })
        #expect(shelf.height("a") == 4)
        #expect(shelf.height("x") == 0)
    }

    @Test func foldersThatPointAtEachOtherEnd() {
        let shelf = LibraryShelf(Library(items: [], folders: [folder("a", "b"), folder("b", "a")]))
        #expect(shelf.path("a").count == 2)
        #expect(shelf.places(for: .folder("a")).map(\.folder) == [nil])
    }

    @Test func wordsLookThroughEveryFolderAndNoneLookInTheOpenOne() {
        let sent = file("1", "Teklif.pdf"), kept = file("raporlar/ocak.xlsx", "ocak.xlsx", kind: .folder), photo = file("2", "foto.jpg", mime: "image/jpeg")
        let shelf = LibraryShelf(Library(items: [sent, kept, photo], folders: [folder("a")], placement: ["1": "a", "2": "gone"]))
        #expect(shelf.listed(.all, words: "", open: nil) == [kept, photo], "one in a folder that is gone is at the top")
        #expect(shelf.listed(.all, words: "", open: "a") == [sent])
        #expect(shelf.listed(.all, words: "teklif", open: nil) == [sent])
        #expect(shelf.listed(.files, words: "RAPORLAR", open: "a") == [kept], "a file of the bot's folder is found by its path")
        #expect(shelf.listed(.media, words: "", open: nil) == [photo])
    }

    @Test func aFileOfAThreadsFolderSaysOnlyTheFoldersInIt() {
        #expect(file("threads/t1/a.txt", "a.txt", kind: .folder).ownFolder == nil)
        #expect(file("threads/t1/out/x/a.txt", "a.txt", kind: .folder).ownFolder == "out/x")
        #expect(file("raporlar/a.txt", "a.txt", kind: .folder).ownFolder == "raporlar")
        #expect(file("a.txt", "a.txt", kind: .folder).ownFolder == nil)
        #expect(file("raporlar/a.txt", "a.txt").ownFolder == nil)
    }
}
