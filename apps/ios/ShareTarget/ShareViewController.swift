import LocalAuthentication
import OrbKit
import SwiftUI
import UIKit
import UniformTypeIdentifiers

/// OpenRustBot in the share sheet of other apps: what was shared goes to a bot's chat. With the open server's key in the
/// app group the extension sends it itself; otherwise, or when sending fails, the share waits in the app group and the
/// app sends it once it is open.
final class ShareViewController: UIViewController {
    private var model: ShareModel?
    private var started = false

    override func viewDidLoad() {
        super.viewDidLoad()
        let model = ShareModel(
            items: extensionContext?.inputItems as? [NSExtensionItem] ?? [],
            finish: { [weak self] in self?.extensionContext?.completeRequest(returningItems: nil) },
            openApp: { [weak self] url in self?.openApp(url) }
        )
        self.model = model
        let host = UIHostingController(rootView: ShareView(model: model))
        addChild(host)
        host.view.frame = view.bounds
        host.view.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        view.addSubview(host.view)
        host.didMove(toParent: self)
    }

    /// Face ID is asked only once the sheet is on screen; asked earlier, it fails at once.
    override func viewDidAppear(_ animated: Bool) {
        super.viewDidAppear(animated)
        guard let model, model.stage == .loading, !started else { return }
        started = true
        Task { await model.start() }
    }

    /// An extension may not open its app directly; the application object found along the responder chain can. Its
    /// `open` is out of an extension's API, so it is called by its selector.
    private func openApp(_ url: URL) {
        typealias Open = @convention(c) (AnyObject, Selector, URL, NSDictionary, AnyObject?) -> Void
        let selector = NSSelectorFromString("openURL:options:completionHandler:")
        var responder: UIResponder? = self
        while let current = responder {
            if let application = current as? UIApplication, application.responds(to: selector) {
                unsafeBitCast(application.method(for: selector), to: Open.self)(application, selector, url, NSDictionary(), nil)
                return
            }
            responder = current.next
        }
    }
}

@MainActor
@Observable
final class ShareModel {
    enum Stage: Equatable {
        case loading
        case ready
        case sending
        /// The app's lock is on and the person has not proven who they are yet.
        case locked
        /// Words for the person, and whether the app can be opened to send the share.
        case note(String, openApp: Bool)
    }

    /// Larger files are not taken, as in the app's own composer.
    static let maxFile = 25 * 1024 * 1024

    var stage = Stage.loading
    var text = ""
    var files: [QueuedShare.File] = []
    var bots: [ShareDirectory.Bot] = []
    var chosen: String?
    /// Some shared files were too large and stay out.
    var leftOut = false

    private let items: [NSExtensionItem]
    private let finish: () -> Void
    private let openAppURL: (URL) -> Void
    private let id = UUID().uuidString
    private var directory: ShareDirectory?
    private var queued = false

    init(items: [NSExtensionItem], finish: @escaping () -> Void, openApp: @escaping (URL) -> Void) {
        self.items = items
        self.finish = finish
        openAppURL = openApp
    }

    func start() async {
        // The bots' names are the app's, behind its lock when the person turned that on.
        if UserDefaults(suiteName: SealKeyStore.group)?.bool(forKey: "lockWithFaceID") == true {
            stage = .locked
            guard await Self.prove() else { return }
            stage = .loading
        }
        guard let directory = ShareDirectory.load(), !directory.bots.isEmpty else {
            stage = .note(String(localized: "Open OpenRustBot and connect to a server first; its bots are then listed here."), openApp: true)
            return
        }
        self.directory = directory
        bots = directory.bots
        chosen = bots.first { $0.chat == ShareDirectory.lastChat }?.chat ?? bots.first?.chat
        await read()
        if text.isEmpty && files.isEmpty {
            stage = .note(String(localized: "Nothing here can be sent to a bot."), openApp: false)
            return
        }
        stage = .ready
    }

    static func prove() async -> Bool {
        let context = LAContext()
        guard context.canEvaluatePolicy(.deviceOwnerAuthentication, error: nil) else { return true }
        return (try? await context.evaluatePolicy(.deviceOwnerAuthentication, localizedReason: String(localized: "Unlock OpenRustBot"))) ?? false
    }

    /// The shared words and links go to the message; pictures and files are copied into the share's folder, one at a
    /// time, so a few large ones are never all held at once.
    private func read() async {
        guard let folder = ShareQueue.folder(id) else { return }
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        var words: [String] = []
        for provider in items.flatMap({ $0.attachments ?? [] }) {
            if provider.hasItemConformingToTypeIdentifier(UTType.url.identifier),
               !provider.hasItemConformingToTypeIdentifier(UTType.fileURL.identifier),
               let url = try? await provider.loadItem(forTypeIdentifier: UTType.url.identifier) as? URL {
                words.append(url.absoluteString)
            } else if provider.hasItemConformingToTypeIdentifier(UTType.plainText.identifier),
                      let line = try? await provider.loadItem(forTypeIdentifier: UTType.plainText.identifier) as? String {
                words.append(line)
            } else if let file = await copy(provider, into: folder) {
                files.append(file)
            }
        }
        text = words.joined(separator: "\n")
    }

    private func copy(_ provider: NSItemProvider, into folder: URL) async -> QueuedShare.File? {
        guard let type = provider.registeredContentTypes.first(where: { $0.conforms(to: .data) || $0.conforms(to: .image) || $0.conforms(to: .movie) })
        else { return nil }
        let base = provider.suggestedName ?? String(localized: "file")
        let ext = type.preferredFilenameExtension.map { base.hasSuffix(".\($0)") ? "" : ".\($0)" } ?? ""
        let name = unique(base + ext)
        let target = folder.appendingPathComponent(name)
        let copied: Bool = await withCheckedContinuation { done in
            // The file handed over is gone when the call returns, so it is copied inside it.
            _ = provider.loadFileRepresentation(for: type) { url, _, _ in
                guard let url else { return done.resume(returning: false) }
                done.resume(returning: (try? FileManager.default.copyItem(at: url, to: target)) != nil)
            }
        }
        if !copied {
            // A picture made in memory, such as a screenshot, comes as its bytes only.
            let written: Bool = await withCheckedContinuation { done in
                _ = provider.loadDataRepresentation(for: type) { data, _ in
                    done.resume(returning: data.map { (try? $0.write(to: target)) != nil } ?? false)
                }
            }
            guard written else { return nil }
        }
        let size = (try? FileManager.default.attributesOfItem(atPath: target.path)[.size] as? Int) ?? 0
        guard size <= Self.maxFile else {
            try? FileManager.default.removeItem(at: target)
            leftOut = true
            return nil
        }
        return QueuedShare.File(name: name, mime: type.preferredMIMEType ?? "application/octet-stream")
    }

    /// Two shared files of one name stay apart.
    private func unique(_ name: String) -> String {
        guard files.contains(where: { $0.name == name }) else { return name }
        let url = URL(fileURLWithPath: name)
        let stem = url.deletingPathExtension().lastPathComponent
        let ext = url.pathExtension.isEmpty ? "" : ".\(url.pathExtension)"
        var n = 2
        while files.contains(where: { $0.name == "\(stem)-\(n)\(ext)" }) { n += 1 }
        return "\(stem)-\(n)\(ext)"
    }

    func send() async {
        guard let directory, let chat = chosen else { return }
        let share = QueuedShare(id: id, server: directory.server, chat: chat, text: text.trimmingCharacters(in: .whitespacesAndNewlines), files: files)
        // Kept before anything is sent, so a share the extension is ended in the middle of is not lost.
        do {
            try ShareQueue.add(share)
            queued = true
        } catch {
            stage = .note(String(localized: "Could not send: \(Self.reason(error))"), openApp: false)
            return
        }
        ShareDirectory.lastChat = chat
        guard let endpoint = ShareKey.load(server: directory.server)?.endpoint else {
            // A server through openrustbot.com is reached by the app; it sends the share as it opens.
            return openApp(chat: chat)
        }
        stage = .sending
        do {
            try await ShareQueue.send(share, with: Api(endpoint: endpoint))
            ShareQueue.remove(id)
            finish()
        } catch {
            stage = .note(String(localized: "Could not send: \(Self.reason(error)). OpenRustBot sends it the next time it opens."), openApp: true)
        }
    }

    /// The error's words without their closing full stop, which the sentence around them adds.
    private static func reason(_ error: Error) -> String {
        var words = error.localizedDescription.trimmingCharacters(in: .whitespacesAndNewlines)
        while words.hasSuffix(".") { words.removeLast() }
        return words
    }

    func openApp(chat: String? = nil) {
        var link = URLComponents()
        link.scheme = "openrustbot"
        link.host = "share"
        if let chat = chat ?? (queued ? chosen : nil) { link.queryItems = [URLQueryItem(name: "chat", value: chat)] }
        if let url = link.url { openAppURL(url) }
        finish()
    }

    /// Ends the share; one that was not kept to be sent takes its copies along.
    func close() {
        if !queued { ShareQueue.remove(id) }
        finish()
    }
}

struct ShareView: View {
    @Bindable var model: ShareModel

    var body: some View {
        NavigationStack {
            content
                .navigationTitle("OpenRustBot")
                .navigationBarTitleDisplayMode(.inline)
                .toolbar {
                    ToolbarItem(placement: .cancellationAction) {
                        Button(String(localized: "Cancel")) { model.close() }
                    }
                    if model.stage == .ready {
                        ToolbarItem(placement: .confirmationAction) {
                            Button(String(localized: "Send")) { Task { await model.send() } }
                                .disabled(model.chosen == nil)
                        }
                    }
                }
        }
    }

    @ViewBuilder var content: some View {
        switch model.stage {
        case .loading:
            ProgressView()
        case .sending:
            VStack(spacing: 12) {
                ProgressView()
                Text("Sending…").foregroundStyle(.secondary)
            }
        case .locked:
            VStack(spacing: 16) {
                Text("OpenRustBot is locked.")
                Button(String(localized: "Unlock")) { Task { await model.start() } }
                    .buttonStyle(.borderedProminent)
            }
        case .note(let words, let openApp):
            VStack(spacing: 16) {
                Text(words).multilineTextAlignment(.center)
                if openApp {
                    Button(String(localized: "Open OpenRustBot")) { model.openApp() }
                        .buttonStyle(.borderedProminent)
                }
            }
            .padding(24)
        case .ready:
            Form {
                Section {
                    TextField(String(localized: "Add a message"), text: $model.text, axis: .vertical)
                        .lineLimit(2...8)
                    if !model.files.isEmpty {
                        Label(String(localized: "Files: \(model.files.count)"), systemImage: "paperclip")
                            .foregroundStyle(.secondary)
                    }
                } footer: {
                    if model.leftOut { Text("Files larger than 25 MB were left out.") }
                }
                Section(String(localized: "Send to")) {
                    ForEach(model.bots) { bot in
                        Button { model.chosen = bot.chat } label: { row(bot) }
                    }
                }
            }
        }
    }

    func row(_ bot: ShareDirectory.Bot) -> some View {
        HStack(spacing: 12) {
            Text(String(bot.name.prefix(1)).uppercased())
                .font(.system(size: 15, weight: .semibold))
                .foregroundStyle(.white)
                .frame(width: 32, height: 32)
                .background(Circle().fill(Color(hex: bot.color) ?? .gray))
            Text(bot.name).foregroundStyle(.primary).lineLimit(1)
            Spacer()
            if model.chosen == bot.chat {
                Image(systemName: "checkmark").foregroundStyle(.tint)
            }
        }
    }
}

extension Color {
    /// `#rrggbb`, or nothing for anything else.
    init?(hex: String?) {
        guard let hex, hex.hasPrefix("#"), hex.count == 7, let value = UInt32(hex.dropFirst(), radix: 16) else { return nil }
        self.init(red: Double((value >> 16) & 0xFF) / 255, green: Double((value >> 8) & 0xFF) / 255, blue: Double(value & 0xFF) / 255)
    }
}
