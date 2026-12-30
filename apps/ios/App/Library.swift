import OrbKit
import SwiftUI

/// The files and pages of the person's chats with a bot, in folders of their own: looked through a folder at a time,
/// or all at once by words. The server keeps the folders for the person alone.
struct LibraryView: View {
    let api: Api
    let bot: Bot
    @State private var shelf: LibraryShelf?
    @State private var kind = LibraryShelf.Kind.all
    @State private var find = ""
    /// The folder looked into; none for the top.
    @State private var open: String?
    @State private var all = false
    @State private var moving: Moved?
    @State private var naming: NameAsk?
    @State private var asking: Ask?
    /// The entry being fetched to be shown.
    @State private var fetching: String?
    @State private var shown: URL?
    @State private var page: OpenedPage?
    @State private var looking: MediaLook?
    @State private var problem: String?
    @State private var unread: String?

    /// How many entries show before all are asked for.
    private static let first = 6

    struct Moved: Identifiable {
        let what: LibraryShelf.Moving
        let name: String
        var id: String { switch what { case .item(let k): "i\(k)"; case .folder(let f): "f\(f)" } }
    }

    var browsing: Bool { find.typed.isEmpty }

    var body: some View {
        Page(title: String(localized: "Library")) {
            if let shelf {
                SearchField(text: $find, prompt: String(localized: "Search"))
                kinds
                if browsing, open != nil { path(shelf) }
                if let problem { ProblemLine(text: problem, comes: true) }
                list(shelf)
            } else if let unread {
                ProblemLine(text: unread)
            } else {
                ProgressView().frame(maxWidth: .infinity, minHeight: 120)
            }
        }
        .toolbar {
            if let shelf {
                ToolbarItem(placement: .primaryAction) { menu(shelf) }
            }
        }
        .refreshable { await read() }
        .task { await read() }
        .onChange(of: find) { all = false }
        .sheet(item: $moving) { moved in
            if let shelf { LibraryPlaces(name: moved.name, places: shelf.places(for: moved.what)) { place(moved.what, in: $0) } }
        }
        .fullScreenCover(item: $page) { PageAppScreen(page: $0) }
        .filePreview($shown)
        .fullScreenCover(item: $looking) { MediaViewer(look: $0, api: api) }
        .names($naming) { problem = $0 }
        .asks($asking) { problem = $0 }
    }

    // MARK: Parts

    var kinds: some View {
        Picker(String(localized: "What to show"), selection: $kind) {
            Text("All").tag(LibraryShelf.Kind.all)
            Text("Pages").tag(LibraryShelf.Kind.pages)
            Text("Media").tag(LibraryShelf.Kind.media)
            Text("Files").tag(LibraryShelf.Kind.files)
        }
        .pickerStyle(.segmented)
        .labelsHidden()
        .onChange(of: kind) { all = false }
    }

    /// The way back up from the folder looked into.
    func path(_ shelf: LibraryShelf) -> some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 6) {
                step(String(localized: "Library"), to: nil)
                ForEach(shelf.path(open), id: \.id) { f in
                    Glyph.chevronRight.image(14).foregroundStyle(Palette.mutedText)
                    step(f.name, to: f.id)
                }
            }
            .padding(.horizontal, 16)
        }
    }

    func step(_ name: String, to folder: String?) -> some View {
        Button(name) { go(folder) }
            .font(.system(size: 16, weight: folder == open ? .semibold : .regular))
            .foregroundStyle(folder == open ? Palette.foreground : Palette.mutedText)
            .buttonStyle(.plain)
            .frame(minHeight: 32)
    }

    @ViewBuilder func menu(_ shelf: LibraryShelf) -> some View {
        let at = shelf.path(open)
        Menu {
            if at.count < libraryFolderLevels {
                Button("New folder", glyph: .plus) {
                    let parent = open
                    naming = NameAsk(title: String(localized: "New folder")) { name in try await change(.create(LibraryFolderChangeCreate(name: name, parent: parent))) }
                }
            }
            if let f = at.last {
                Button("Rename folder", glyph: .pencil) {
                    naming = NameAsk(title: String(localized: "Rename folder"), was: f.name) { name in try await change(.rename(LibraryFolderChangeRename(folder: f.id, name: name))) }
                }
                Button("Move folder", glyph: .moveRight) { moving = Moved(what: .folder(f.id), name: f.name) }
                Button(String(localized: "Delete folder"), glyph: .trash, role: .destructive) {
                    asking = Ask(title: String(localized: "Delete folder"),
                                 words: String(localized: "“\(f.name)” and the folders in it go. Their files and pages stay in the library, at the top."),
                                 yes: String(localized: "Delete")) {
                        try await change(.delete(LibraryFolderChangeDelete(folder: f.id)))
                        open = f.parent
                    }
                }
            }
        } label: { Glyph.folder.image(20) }
            .accessibilityLabel(String(localized: "Folders"))
    }

    @ViewBuilder func list(_ shelf: LibraryShelf) -> some View {
        let inner = browsing ? shelf.inside(open) : []
        let found = shelf.listed(kind, words: find, open: open)
        if shelf.items.isEmpty, shelf.folders.isEmpty {
            PageSection { PageRow(label: String(localized: "No files or pages in your chats with this bot yet.")) }
        } else if found.isEmpty, inner.isEmpty {
            PageSection {
                PageRow(label: browsing && open != nil && kind == .all
                    ? String(localized: "This folder is empty. Hold a file or a page to move it here.")
                    : String(localized: "Nothing matches."))
            }
        } else {
            if !inner.isEmpty {
                PageSection {
                    ForEach(Array(inner.enumerated()), id: \.element.id) { i, f in
                        if i > 0 { RowDivider() }
                        PageRow(label: f.name, symbol: .folder) { go(f.id) }
                    }
                }
            }
            let cut = all ? found : Array(found.prefix(Self.first))
            ForEach(Array(headings(cut).enumerated()), id: \.offset) { _, group in
                PageSection(title: group.title) {
                    ForEach(Array(group.items.enumerated()), id: \.element.key) { i, item in
                        if i > 0 { RowDivider() }
                        entry(item, shelf)
                    }
                }
            }
            if cut.count < found.count {
                PageSection { PageRow(label: String(localized: "Show all (\(found.count))")) { all = true } }
            }
        }
    }

    func entry(_ item: LibraryItem, _ shelf: LibraryShelf) -> some View {
        Button { show(item) } label: {
            HStack(spacing: 12) {
                SwiftUI.Group {
                    if fetching == item.key { ProgressView().controlSize(.small) } else { glyph(item).image(22) }
                }
                .frame(width: 24)
                .foregroundStyle(Palette.foreground)
                VStack(alignment: .leading, spacing: 2) {
                    Text(verbatim: item.name).font(.system(size: 17)).foregroundStyle(Palette.foreground).lineLimit(2)
                    Text(verbatim: about(item, shelf)).font(.system(size: 15)).foregroundStyle(Palette.mutedText).lineLimit(2)
                }
                .multilineTextAlignment(.leading)
                Spacer(minLength: 8)
            }
            .padding(.horizontal, 16)
            .padding(.vertical, 10)
            .frame(minHeight: 52)
            .contentShape(Rectangle())
        }
        .buttonStyle(Pressed(shape: Rectangle()))
        .disabled(fetching != nil)
        .contextMenu {
            // There is somewhere to move it only once there is a folder.
            if !shelf.folders.isEmpty {
                Button("Move to a folder", glyph: .folder) { moving = Moved(what: .item(item.key), name: item.name) }
            }
        }
    }

    // MARK: Words

    func glyph(_ item: LibraryItem) -> Glyph {
        if item.kind == .page { return .globe }
        return item.file?.mime.hasPrefix("image/") == true ? .image : .file
    }

    /// How large it is or that it is a page, when it came, that the person sent it, and where it is kept.
    func about(_ item: LibraryItem, _ shelf: LibraryShelf) -> String {
        [
            item.file.map { ByteCountFormatter.string(fromByteCount: Int64($0.size), countStyle: .file) } ?? String(localized: "library.page", defaultValue: "Page"),
            RoutineRunsSection.time(item.at),
            item.byBot ? nil : String(localized: "sent by you"),
            item.ownFolder,
            browsing ? nil : shelf.folder(of: item)?.name,
        ].compactMap { $0 }.joined(separator: " · ")
    }

    func headings(_ items: [LibraryItem]) -> [(title: String, items: [LibraryItem])] {
        let week = Date().addingTimeInterval(-7 * 86_400)
        var out: [(title: String, items: [LibraryItem])] = []
        for item in items {
            let at = Date(timeIntervalSince1970: Double(item.at) / 1000)
            let title = Calendar.current.isDateInToday(at) ? String(localized: "Today") : at > week ? String(localized: "This week") : String(localized: "Older")
            if out.last?.title == title { out[out.count - 1].items.append(item) } else { out.append((title, [item])) }
        }
        return out
    }

    // MARK: Work

    func go(_ folder: String?) {
        withMotion { open = folder }
        all = false
        problem = nil
    }

    func read() async {
        do {
            take(try await api.library(bot: bot.id))
            unread = nil
        } catch {
            if !Task.isCancelled, shelf == nil { unread = error.localizedDescription }
        }
    }

    func take(_ library: Library) {
        let now = LibraryShelf(library)
        shelf = now
        // A folder deleted, here or on another device, is left for the top.
        if let at = open, now.path(at).isEmpty { open = nil }
    }

    func change(_ change: LibraryFolderChange) async throws {
        take(try await api.changeLibraryFolders(bot: bot.id, change))
    }

    func place(_ what: LibraryShelf.Moving, in folder: String?) {
        attempt { problem = $0 } _: {
            switch what {
            case .item(let key): try await change(.place(LibraryFolderChangePlace(items: [key], folder: folder)))
            case .folder(let id): try await change(.move(LibraryFolderChangeMove(folder: id, parent: folder)))
            }
        }
    }

    /// A picture or a video of the library, by where the server has it.
    func media(_ item: LibraryItem) -> MediaItem? {
        guard item.isFile, let file = item.file else { return nil }
        return MediaItem(item.kind == .folder ? .folder(bot: bot.id, path: file.id) : .sent(file.id), name: item.name)
    }

    func show(_ item: LibraryItem) {
        // Pictures and videos open among those the list has, to be looked through.
        if let shelf, let one = media(item) {
            looking = MediaLook(items: shelf.listed(kind, words: find, open: open).compactMap(media), at: one)
            return
        }
        fetching = item.key
        problem = nil
        Task {
            defer { fetching = nil }
            do {
                if let file = item.file, item.isFile {
                    let data = item.kind == .folder ? try await api.libraryFile(bot: bot.id, path: file.id) : try await api.download(file: file.id)
                    shown = try shownFile(data, name: item.name)
                } else if let link = item.link {
                    page = OpenedPage(id: link, name: item.name, url: try await api.pageURL(link: link))
                }
            } catch {
                problem = fetchFailure(error)
            }
        }
    }
}

/// `data` as a file under `name`, which the phone shows and shares it by. One folder, emptied each time, so that files
/// looked at do not gather on the phone.
func shownFile(_ data: Data, name: String) throws -> URL {
    let folder = FileManager.default.temporaryDirectory.appendingPathComponent("shown", isDirectory: true)
    try? FileManager.default.removeItem(at: folder)
    try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
    let last = (name.replacingOccurrences(of: ":", with: "-") as NSString).lastPathComponent
    let at = folder.appendingPathComponent(["", ".", "..", "/"].contains(last) ? "file" : last)
    try data.write(to: at, options: .atomic)
    return at
}

/// Where an entry or a folder may go.
private struct LibraryPlaces: View {
    let name: String
    let places: [LibraryShelf.Place]
    let pick: (String?) -> Void
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            Page(title: name) {
                PageSection(title: String(localized: "Move to:")) {
                    ForEach(Array(places.enumerated()), id: \.offset) { i, place in
                        if i > 0 { RowDivider() }
                        PageRow(label: place.path.isEmpty ? String(localized: "Library") : place.path.joined(separator: " / "), symbol: .folder) {
                            pick(place.folder)
                            dismiss()
                        }
                    }
                }
            }
            .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } } }
        }
        .presentationDetents([.medium, .large])
    }
}
