import AVFoundation
import AVKit
import ImageIO
import OrbKit
import SwiftUI

/// The files a person sent with a message, under its words.
struct SentFiles: View {
    let message: ChatMessage
    let store: ChatStore
    let api: Api

    var body: some View {
        ForEach(Array(message.parts.enumerated()), id: \.offset) { _, part in
            if case .file(let f) = part { SentFile(file: f, store: store, api: api) }
        }
    }
}

/// A file of a message: a picture or a video as itself, any other as its name.
struct SentFile: View {
    let file: PartFile
    let store: ChatStore
    let api: Api

    var body: some View {
        if let item = MediaItem(file) {
            ChatPicture(item: item, size: Int64(file.size), store: store, api: api)
        } else {
            FileChip(file: file, api: api)
        }
    }
}

/// A picture where it was sent or named, a video as its first frame with a play mark; a tap opens either over the whole
/// screen, among the chat's others. A bot that made a video with its own commands writes where it put it, and the
/// person should see the video, not a path to copy.
struct ChatPicture: View {
    let item: MediaItem
    /// The size a message tells; a file a reply names is asked for its own.
    var size: Int64? = nil
    let store: ChatStore
    let api: Api
    @State private var image: UIImage?
    @State private var unseen = false
    @State private var looking: MediaLook?

    /// The largest file brought down only to be shown; a larger one still opens with a tap.
    static let most: Int64 = 25 << 20
    static let box = CGSize(width: 260, height: 240)

    var body: some View {
        if unseen, case .named = item.source {
            // A path that is no file, or one the bot has deleted since: the words that name it are all there is.
            EmptyView()
        } else {
            Button { looking = MediaLook(items: allMedia(store.messages), at: item) } label: { face }
                .buttonStyle(.plain)
                .accessibilityLabel(Text(verbatim: item.name))
                .fullScreenCover(item: $looking) { MediaViewer(look: $0, api: api) }
                .task(id: item) { await read() }
        }
    }

    @ViewBuilder private var face: some View {
        if let image {
            let fitted = Self.fitted(image.size)
            Image(uiImage: image).resizable()
                .frame(width: fitted.width, height: fitted.height)
                .overlay { if item.kind == .video { PlayMark() } }
                .clipShape(RoundedRectangle(cornerRadius: 18))
                .overlay(RoundedRectangle(cornerRadius: 18).stroke(Palette.border, lineWidth: 1))
        } else if unseen {
            HStack(spacing: 8) {
                (item.kind == .video ? Glyph.play : .image).image()
                    .frame(width: 32, height: 32)
                    .background(Palette.muted, in: RoundedRectangle(cornerRadius: 9))
                Text(verbatim: item.name).font(.system(size: 16)).lineLimit(1)
            }
            .foregroundStyle(Palette.foreground)
            .padding(5)
            .padding(.trailing, 8)
            .overlay(RoundedRectangle(cornerRadius: 14).stroke(Palette.border, lineWidth: 1))
        } else {
            Palette.muted
                .frame(width: 200, height: 150)
                .overlay { ProgressView().controlSize(.small) }
                .clipShape(RoundedRectangle(cornerRadius: 18))
        }
    }

    /// As large as the box lets it be, and no larger than it is.
    static func fitted(_ size: CGSize) -> CGSize {
        guard size.width > 0, size.height > 0 else { return box }
        let scale = min(box.width / size.width, box.height / size.height, 1)
        return CGSize(width: max(size.width * scale, 44), height: max(size.height * scale, 44))
    }

    private func read() async {
        let key = String(describing: item.source) as NSString
        if let kept = chatPictures.object(forKey: key) { return image = kept }
        do {
            var size = size
            if size == nil { size = try await api.mediaSize(item) }
            guard (size ?? 0) <= Self.most else { return unseen = true }
            let small = try await SmallPicture.of(item, api: api)
            chatPictures.setObject(small, forKey: key, cost: Int(small.size.width * small.scale * small.size.height * small.scale * 4))
            image = small
        } catch {
            if !Task.isCancelled { unseen = true }
        }
    }
}

private struct PlayMark: View {
    var body: some View {
        Image(systemName: "play.fill")
            .font(.system(size: 20))
            .foregroundStyle(.white)
            .frame(width: 52, height: 52)
            .background(.black.opacity(0.55), in: Circle())
    }
}

/// The pictures shown in chats lately, small, so that one scrolled away and back is there at once. `NSCache` lets go of
/// them when memory is short.
private nonisolated(unsafe) let chatPictures: NSCache<NSString, UIImage> = {
    let cache = NSCache<NSString, UIImage>()
    cache.totalCostLimit = 64 << 20
    return cache
}()

/// A file brought down and made as small as the chat shows it, so a long chat of photos does not fill the memory.
private enum SmallPicture {
    /// The longest side kept: the box at the sharpest screen's scale.
    nonisolated static let longest = 780

    static func of(_ item: MediaItem, api: Api) async throws -> UIImage {
        switch item.kind {
        case .picture:
            let data = try await api.media(item)
            return try await Task.detached(priority: .userInitiated) { try picture(data) }.value
        case .video:
            // The frame is read from a file, the copy the viewer opens.
            return try await frame(try await mediaFile(item, api: api))
        }
    }

    nonisolated static func picture(_ data: Data) throws -> UIImage {
        // Read at the small size at once: whole, a photo takes fifty times the memory, and one that says it is larger
        // than the memory would end the app.
        let options: [CFString: Any] = [
            kCGImageSourceCreateThumbnailFromImageAlways: true, kCGImageSourceCreateThumbnailWithTransform: true, kCGImageSourceThumbnailMaxPixelSize: longest,
        ]
        guard let source = CGImageSourceCreateWithData(data as CFData, nil),
              let image = CGImageSourceCreateThumbnailAtIndex(source, 0, options as CFDictionary) else { throw CocoaError(.fileReadCorruptFile) }
        return UIImage(cgImage: image, scale: 2, orientation: .up)
    }

    static func frame(_ file: URL) async throws -> UIImage {
        let reader = AVAssetImageGenerator(asset: AVURLAsset(url: file))
        reader.appliesPreferredTrackTransform = true
        reader.maximumSize = CGSize(width: longest, height: longest)
        return UIImage(cgImage: try await reader.image(at: .zero).image, scale: 2, orientation: .up)
    }
}

/// The file itself, kept under its own name, which Quick Look shows and shares it by. One sent with a message never
/// changes and is brought down once; a bot writes a file of its folders anew at the path it had.
func mediaFile(_ item: MediaItem, api: Api) async throws -> URL {
    let place: String = switch item.source {
    case .sent(let id): id
    case .named(let chat, _): chat
    case .folder(let bot, _): bot
    }
    let folder = FileManager.default.temporaryDirectory.appendingPathComponent("files", isDirectory: true).appendingPathComponent(place, isDirectory: true)
    let name = (item.name as NSString).lastPathComponent
    let at = folder.appendingPathComponent(["", ".", "..", "/"].contains(name) ? "file" : name)
    if case .sent = item.source, FileManager.default.fileExists(atPath: at.path) { return at }
    let data = try await api.media(item)
    try Task.checkCancellation()
    try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
    try data.write(to: at, options: .atomic)
    return at
}

/// Pictures and videos to look through, and the one looked at first.
struct MediaLook: Identifiable {
    let items: [MediaItem]
    let first: Int
    var id: MediaItem.Source { items[first].source }

    init(items: [MediaItem], at item: MediaItem) {
        let at = items.firstIndex { $0.source == item.source }
        // Not among the others when the list changed under the tap: then it is looked at alone.
        (self.items, first) = at.map { (items, $0) } ?? ([item], 0)
    }
}

/// A picture or a video over the whole screen, with the ones before and after it a tap away, so that a chat's pictures
/// are looked through without closing each.
struct MediaViewer: View {
    let api: Api
    @State private var items: [MediaItem]
    @State private var at: Int
    /// The way the person last went, and goes on when a file turns out not to be there.
    @State private var back = false
    @State private var file: URL?
    @State private var problem: String?
    @Environment(\.dismiss) private var dismiss

    init(look: MediaLook, api: Api) {
        self.api = api
        _items = State(initialValue: look.items)
        _at = State(initialValue: look.first)
    }

    var body: some View {
        VStack(spacing: 0) {
            PreviewBar(name: items[at].name, file: file) {
                if items.count > 1 {
                    IconButton(symbol: .chevronLeft, label: "Previous") { go(back: true) }.disabled(at == 0).opacity(at == 0 ? 0.35 : 1)
                    IconButton(symbol: .chevronRight, label: "Next") { go(back: false) }.disabled(at == items.count - 1).opacity(at == items.count - 1 ? 0.35 : 1)
                }
            }
            if let file {
                if items[at].kind == .video {
                    VideoFile(file: file).id(file)
                } else {
                    QuickLookFile(file: file).id(file).ignoresSafeArea(edges: .bottom)
                }
            } else if let problem {
                Text(verbatim: problem).font(.system(size: 16)).foregroundStyle(Palette.mutedText).multilineTextAlignment(.center)
                    .padding(24).frame(maxWidth: .infinity, maxHeight: .infinity)
            } else {
                ProgressView().frame(maxWidth: .infinity, maxHeight: .infinity)
            }
        }
        .background { Palette.background.ignoresSafeArea() }
        .accessibilityAction(.escape) { dismiss() }
        .task(id: items[at].source) {
            (file, problem) = (nil, nil)
            let item = items[at]
            do {
                let read = try await mediaFile(item, api: api)
                if !Task.isCancelled { file = read }
            } catch {
                guard !Task.isCancelled else { return }
                // A reply can name a file that is not there: it is passed over, as the chat shows nothing for it either.
                if items.count > 1, (error as? ServerError)?.status == 404 {
                    let to = back ? max(at - 1, 0) : min(at, items.count - 2)
                    items.remove(at: at)
                    at = to
                } else {
                    problem = fetchFailure(error)
                }
            }
        }
    }

    private func go(back: Bool) {
        self.back = back
        at += back ? -1 : 1
    }
}

/// A video with the system's own controls. It stops when it is left.
private struct VideoFile: View {
    @State private var player: AVPlayer

    init(file: URL) { _player = State(initialValue: AVPlayer(url: file)) }

    var body: some View {
        VideoPlayer(player: player)
            .onAppear {
                // Heard with the phone on silent too: the person pressed play.
                try? AVAudioSession.sharedInstance().setCategory(.playback, mode: .moviePlayback)
                player.play()
            }
            .onDisappear {
                player.pause()
                try? AVAudioSession.sharedInstance().setActive(false, options: .notifyOthersOnDeactivation)
            }
    }
}
