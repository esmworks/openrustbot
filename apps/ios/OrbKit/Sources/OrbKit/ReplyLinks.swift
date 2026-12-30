import Foundation

/// What a link in a bot's reply opens.
public enum ReplyLink: Equatable, Sendable {
    /// A file in the chat's folders, by the path the server is asked for.
    case file(String)
    /// A chat of this app, by its id, from the link its menu copies.
    case chat(String)
    /// A web or mail address.
    case web(URL)
}

/// What the link `url` of a bot's words (`shownWords`) opens, or nil for one the app does not follow: what a bot
/// writes is not trusted to start another app by its scheme, nor to sign this one in or add a server to it.
public func replyLink(_ url: URL) -> ReplyLink? {
    // Reading the Markdown escaped what a URL cannot hold, such as the `ç` of a file's name, and the server looks for
    // the name as it is. The whole text is read, not the URL's path, which would end at a `?` or `#` in the name.
    let written = url.absoluteString.removingPercentEncoding ?? url.absoluteString
    if looksLikeFile(written) { return .file(plainPath(written)) }
    if let chat = chat(fromLink: url) { return .chat(chat) }
    return webLink(url.absoluteString).map { .web($0) }
}

/// A file's path as the server takes it. Codex links a file it made as `sandbox:/data/…/x.csv`: the word before the
/// path only says the file is on the agent's computer, where the server looks for it anyway.
func plainPath(_ text: String) -> String {
    text.hasPrefix("sandbox:") ? String(text.dropFirst("sandbox:".count)) : text
}

private let fileKinds: Set<String> = [
    "pdf", "md", "txt", "csv", "tsv", "json", "xls", "xlsx", "doc", "docx", "ppt", "pptx", "odt", "ods", "html", "htm",
    "png", "jpg", "jpeg", "gif", "webp", "bmp", "svg", "zip", "mp3", "wav", "m4a", "aac", "mp4", "m4v", "mov", "webm",
]

/// Whether a link names a file rather than an address, by the desktop's rules, so a link opens on both or on neither.
func looksLikeFile(_ text: String) -> Bool {
    let plain = plainPath(text)
    let local = plain.hasPrefix("file://")
    let path = local ? String(plain.dropFirst("file://".count)) : plain
    guard !path.isEmpty, path.utf8.count <= 300,
          !path.unicodeScalars.contains(where: { $0.properties.generalCategory == .control || "<>\"|`".unicodeScalars.contains($0) })
    else { return false }
    // A word and a colon before any slash is a scheme, which only `file://` may be.
    if !local, let colon = path.firstIndex(of: ":"), !path[..<colon].contains("/") { return false }
    let name = path.split(separator: "/", omittingEmptySubsequences: false).last ?? ""
    guard let dot = name.lastIndex(of: "."), dot != name.startIndex else { return false }
    return fileKinds.contains(name[name.index(after: dot)...].lowercased())
}

/// Whether text written as code names a file. Its name holds no space: code with one is more often a command
/// (`cat notes.txt`), where a link's target can only be the file.
func codeNamesFile(_ text: String) -> Bool {
    looksLikeFile(text) && !(text.split(separator: "/").last ?? "").contains(" ")
}
