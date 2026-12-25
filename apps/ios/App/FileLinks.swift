import OrbKit
import QuickLook
import SwiftUI

/// Follows the links in a bot's words. Left to the system, a link to a file the bot made opened nothing and said
/// nothing: the file is on the server. It is fetched from the chat's folders and shown with Quick Look, as a file the
/// bot sent is; a chat's link and a web or mail address open as before, and nothing else does.
struct FileLinks: ViewModifier {
    /// The chat whose words these are: the server looks for the file in its folders.
    let chat: String
    let api: Api
    /// The file being fetched, begun by the last press.
    @State private var fetch: Task<Void, Never>?
    @State private var shown: URL?
    @State private var fetching = false
    @State private var failed: String?

    func body(content: Content) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            content
            if fetching {
                ProgressView().controlSize(.small)
            } else if let failed {
                Text(verbatim: failed).font(.system(size: 13)).foregroundStyle(Palette.destructive)
            }
        }
        .environment(\.openURL, OpenURLAction { url in
            switch replyLink(url) {
            case .file(let path):
                // One file at a time: another link pressed meanwhile takes the place of the one still coming.
                fetch?.cancel()
                fetch = Task { await open(path) }
                return .handled
            case .chat(let id):
                Notices.shared.opened = id
                return .handled
            case .web(let address): return .systemAction(address)
            case nil: return .discarded
            }
        })
        .quickLookPreview($shown)
    }

    /// Fetches the file and shows it.
    func open(_ path: String) async {
        fetching = true
        failed = nil
        do {
            let at = try await fetchedChatFile(path, chat: chat, api: api)
            guard !Task.isCancelled else { return }
            shown = at
        } catch {
            guard !Task.isCancelled else { return }
            failed = fetchFailure(error)
        }
        fetching = false
    }
}

/// Fetches a file from the folders of `chat`'s bot, kept under its own name, which Quick Look shows and shares it by.
/// Always fetched again, as a bot writes a file anew at the path it had.
func fetchedChatFile(_ path: String, chat: String, api: Api) async throws -> URL {
    let data = try await api.chatFile(chat: chat, path: path)
    try Task.checkCancellation()
    let folder = FileManager.default.temporaryDirectory.appendingPathComponent("links", isDirectory: true).appendingPathComponent(chat, isDirectory: true)
    let at = folder.appendingPathComponent((path as NSString).lastPathComponent)
    try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
    try data.write(to: at, options: .atomic)
    return at
}

/// Why a file of the bot's folders could not be fetched, in the person's words.
func fetchFailure(_ error: Error) -> String {
    (error as? ServerError)?.status == 404 ? String(localized: "This file is not on the server.") : error.localizedDescription
}

extension View {
    /// Opens the links in a bot's words, written in `chat`.
    func opensLinks(chat: String, api: Api) -> some View { modifier(FileLinks(chat: chat, api: api)) }
}
