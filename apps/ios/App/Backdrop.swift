import ImageIO
import OrbKit
import PhotosUI
import SwiftUI
import UniformTypeIdentifiers

/// A picture of the person's own behind the bot list and the chat, kept on this phone like the other look choices. It
/// lies under a veil of the theme's own background that keeps the words over it readable, and the list frosts it, as a
/// list is read rather than looked at. What floats over it (cards, bubbles, menus) keeps its own fill.
///
/// It is written and read on the main thread only; a picture is made ready off it.
@MainActor @Observable
final class Backdrop {
    static let now = Backdrop()

    /// How much of the theme's background lies over the picture, in percent.
    static let dims = [0, 15, 30, 45, 60, 75, 85]
    /// Sharp on the largest iPad, small enough to load at once.
    nonisolated static let longEdge = 2560
    /// A larger file is not a photo that turns into a picture quickly.
    nonisolated static let mostBytes = 40 * 1024 * 1024

    enum Refused: Error { case tooLarge, unreadable }

    private(set) var picture: UIImage?
    var dim: Int { didSet { UserDefaults.standard.set(dim, forKey: "look.backdropDim") } }
    var blur: Bool { didSet { UserDefaults.standard.set(blur, forKey: "look.backdropBlur") } }

    private init() {
        let kept = UserDefaults.standard
        let dim = kept.object(forKey: "look.backdropDim") as? Int ?? 45
        self.dim = Self.dims.contains(dim) ? dim : 45
        blur = kept.object(forKey: "look.backdropBlur") as? Bool ?? true
        // Read off the main thread, so the app opens without waiting for it.
        Task {
            let read = await Task.detached { UIImage(contentsOfFile: Self.file.path)?.preparingForDisplay() }.value
            if picture == nil { picture = read }
        }
    }

    nonisolated static var file: URL { URL.applicationSupportDirectory.appending(path: "backdrop.jpg") }

    /// Takes a photo: turned the way it is meant to be seen, no larger than needed, and without what the camera wrote
    /// into it, the place it was taken among others.
    func take(_ data: Data) async throws {
        picture = try await Task.detached {
            guard data.count <= Self.mostBytes else { throw Refused.tooLarge }
            guard let source = CGImageSourceCreateWithData(data as CFData, [kCGImageSourceShouldCache: false] as CFDictionary),
                  let small = CGImageSourceCreateThumbnailAtIndex(source, 0, [
                      kCGImageSourceCreateThumbnailFromImageAlways: true,
                      kCGImageSourceCreateThumbnailWithTransform: true,
                      kCGImageSourceThumbnailMaxPixelSize: Self.longEdge,
                  ] as CFDictionary) else { throw Refused.unreadable }
            let image = UIImage(cgImage: small)
            guard let jpeg = image.jpegData(compressionQuality: 0.86) else { throw Refused.unreadable }
            try FileManager.default.createDirectory(at: .applicationSupportDirectory, withIntermediateDirectories: true)
            try jpeg.write(to: Self.file, options: .atomic)
            return image.preparingForDisplay() ?? image
        }.value
    }

    func remove() throws {
        do { try FileManager.default.removeItem(at: Self.file) } catch CocoaError.fileNoSuchFile {}
        picture = nil
    }
}

/// The ground of a page the picture shows behind: the picture under its veil, or `plain` while none is chosen.
struct Ground: View {
    let plain: Color
    /// A list frosts the picture, when that is on.
    var frosts = false

    var body: some View {
        let look = Backdrop.now
        plain
            .overlay {
                if let picture = look.picture {
                    Image(uiImage: picture).resizable().scaledToFill()
                        .blur(radius: frosts && look.blur ? 24 : 0, opaque: true)
                        .overlay { plain.opacity(veil(Double(look.dim) / 100)) }
                }
            }
            .clipped()
            .ignoresSafeArea()
            .accessibilityHidden(true)
    }

    /// A list's words lie on the picture itself, where a chat's have bubbles of their own, so it is veiled more: its
    /// quiet words were lost over the bright parts.
    func veil(_ dim: Double) -> Double { frosts ? 1 - (1 - dim) / 2 : dim }
}

/// Choosing the picture and how it shows.
struct BackdropSettings: View {
    @State private var item: PhotosPickerItem?
    @State private var busy = false
    @State private var problem: String?

    var body: some View {
        let look = Backdrop.now
        PageSection(title: String(localized: "Background"), footer: String(localized: "A picture of your own behind the bot list and the chat. Kept on this phone.")) {
            PhotosPicker(selection: $item, matching: .images) {
                HStack {
                    Text(look.picture == nil ? "Choose picture" : "Change").font(.system(size: 17)).foregroundStyle(Palette.foreground)
                    Spacer()
                    if busy {
                        ProgressView()
                    } else if let picture = look.picture {
                        Image(uiImage: picture).resizable().scaledToFill().frame(width: 36, height: 36).clipShape(RoundedRectangle(cornerRadius: 8))
                    }
                }
                .padding(.horizontal, 16)
                .frame(minHeight: 52)
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .disabled(busy)
            if look.picture != nil {
                RowDivider()
                MenuRow(label: String(localized: "Background dimming"), value: percent(look.dim)) {
                    ForEach(Backdrop.dims, id: \.self) { d in MenuChoice(title: percent(d), picked: d == look.dim) { look.dim = d } }
                }
                RowDivider()
                ToggleRow(label: String(localized: "Blur it behind the bot list"), isOn: Binding { look.blur } set: { look.blur = $0 })
                RowDivider()
                PageRow(label: String(localized: "Remove background"), destructive: true) {
                    do { try look.remove() } catch { problem = String(localized: "The background could not be saved: \(error.localizedDescription)") }
                }
            }
        }
        .onChange(of: item) {
            guard let picked = item else { return }
            item = nil
            Task { await choose(picked) }
        }
        if let problem { ProblemLine(text: problem) }
    }

    func percent(_ n: Int) -> String { (Double(n) / 100).formatted(.percent.precision(.fractionLength(0))) }

    func choose(_ picked: PhotosPickerItem) async {
        (busy, problem) = (true, nil)
        defer { busy = false }
        do {
            guard let data = try await picked.loadTransferable(type: Data.self) else { throw Backdrop.Refused.unreadable }
            try await Backdrop.now.take(data)
        } catch Backdrop.Refused.tooLarge {
            problem = String(localized: "This file is too large; choose one under 40 MB.")
        } catch Backdrop.Refused.unreadable {
            problem = String(localized: "This file could not be opened as a picture.")
        } catch {
            problem = String(localized: "The background could not be saved: \(error.localizedDescription)")
        }
    }
}
