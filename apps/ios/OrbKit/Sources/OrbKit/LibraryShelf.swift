import Foundation

/// How many levels of folders a bot's library may have; the server turns down a deeper one.
public let libraryFolderLevels = 5

public extension LibraryItem {
    /// What names the entry for its folder: a file's id, a folder file's path, a page's link.
    var key: String { file?.id ?? link ?? name }

    /// A file sent in a chat or one of the bot's folder.
    var isFile: Bool { kind == .file || kind == .folder }

    var isMedia: Bool { file.map { f in ["image/", "audio/", "video/"].contains { f.mime.hasPrefix($0) } } ?? false }

    /// The folder a file of the bot's own folder is in there, without the thread folder that only the server names.
    var ownFolder: String? {
        guard kind == .folder, let path = file?.id, let cut = path.lastIndex(of: "/") else { return nil }
        let parts = path[..<cut].split(separator: "/", omittingEmptySubsequences: false)
        guard parts.first == "threads", parts.count >= 2 else { return String(path[..<cut]) }
        return parts.count == 2 ? nil : parts.dropFirst(2).joined(separator: "/")
    }
}

/// A bot's library as the phone looks through it: its entries, the person's folders and what is in them. The rules
/// match the desktop's (`apps/desktop/src/library_folders.rs`).
public struct LibraryShelf: Equatable, Sendable {
    public enum Kind: CaseIterable, Sendable { case all, pages, media, files }

    public enum Moving: Equatable, Sendable {
        case item(String)
        case folder(String)
    }

    public struct Place: Equatable, Sendable {
        /// None for the top.
        public let folder: String?
        /// The folders down to it, empty for the top.
        public let path: [String]
    }

    public let items: [LibraryItem]
    public let folders: [LibraryFolder]
    let placement: [String: String]

    public init(_ library: Library) {
        items = library.items
        folders = library.folders ?? []
        placement = library.placement ?? [:]
    }

    /// The folder an entry sits in, when it is still one of the person's.
    public func folder(of item: LibraryItem) -> LibraryFolder? {
        placement[item.key].flatMap { id in folders.first { $0.id == id } }
    }

    /// The entries of the kind: with words, those of every folder whose name or path holds them, else those of `open`.
    public func listed(_ kind: Kind, words: String, open: String?) -> [LibraryItem] {
        let words = words.trimmingCharacters(in: .whitespacesAndNewlines)
        return items.filter { item in
            let fits = switch kind {
            case .all: true
            case .pages: item.kind == .page
            case .media: item.isFile && item.isMedia
            case .files: item.isFile && !item.isMedia
            }
            guard fits else { return false }
            if words.isEmpty { return folder(of: item)?.id == open }
            return holds(item.name, typed: words) || (item.kind == .folder && holds(item.file?.id ?? "", typed: words))
        }
    }

    /// The folders in `open`, or at the top.
    public func inside(_ open: String?) -> [LibraryFolder] { folders.filter { $0.parent == open } }

    /// The folders from the top down to `id`.
    public func path(_ id: String?) -> [LibraryFolder] {
        var path: [LibraryFolder] = []
        var at = id
        while let f = folders.first(where: { $0.id == at }), !path.contains(where: { $0.id == f.id }) {
            path.insert(f, at: 0)
            at = f.parent
        }
        return path
    }

    /// The folder and every folder under it.
    func branch(_ id: String) -> Set<String> {
        Set(folders.filter { path($0.id).contains { $0.id == id } }.map(\.id)).union([id])
    }

    /// How many levels of folders are under `id`.
    func height(_ id: String) -> Int {
        (branch(id).map { path($0).count }.max() ?? 0) - path(id).count
    }

    /// Where `moving` may go: the top, then each folder it fits in, by name. A folder does not go into itself, nor
    /// where it would reach too deep.
    public func places(for moving: Moving) -> [Place] {
        var skip: Set<String> = []
        var tall = 0
        if case .folder(let id) = moving {
            skip = branch(id)
            tall = height(id) + 1
        }
        let fits = folders.compactMap { f -> Place? in
            let at = path(f.id)
            guard !skip.contains(f.id), at.count + tall <= libraryFolderLevels else { return nil }
            return Place(folder: f.id, path: at.map(\.name))
        }
        return [Place(folder: nil, path: [])]
            + fits.sorted { $0.path.joined(separator: " / ").localizedStandardCompare($1.path.joined(separator: " / ")) == .orderedAscending }
    }
}
