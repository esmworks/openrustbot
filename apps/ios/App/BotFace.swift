import OrbKit
import PhotosUI
import SwiftUI
import UIKit

/// The face as it will look, above the ways to give it one: a photo, a figure, a drawn shape and its colour, an emoji, or
/// a picture drawn from a description. A photo or a drawing waits for Save like everything on the page, and is then
/// given to the bot, which the server keeps once.
struct FaceCard: View {
    enum Way { case figure, shape, emoji, describe }

    /// The way a bot's saved face was picked.
    static func way(of avatar: String?) -> Way {
        guard let avatar, !avatar.isEmpty else { return .figure }
        if avatar.hasPrefix("object:") { return mascot(String(avatar.dropFirst("object:".count))) == nil ? .shape : .figure }
        return isEmoji(avatar) ? .emoji : .figure
    }

    /// A face written as itself, not the address of a picture.
    static func isEmoji(_ avatar: String) -> Bool { avatar.count <= 2 && !avatar.isEmpty }

    /// The emoji offered: helpers and animals, growing things, light and weather, work, home and food, making and caring.
    static let emoji = [
        "🤖", "🦊", "🐱", "🐶", "🦉", "🐝", "🐢", "🐙", "🦄", "🐼", "🐨", "🦁", "🐸", "🐧",
        "🌱", "🌿", "🍀", "🌸", "🌻", "🌳", "🍄", "⭐", "🌙", "☀️", "⚡", "🔥", "💡", "🌈",
        "📚", "📈", "💼", "🛒", "✈️", "🏠", "☕", "🎨", "🎵", "🎯", "🧠", "🔧", "🩺", "💬",
    ]

    /// The bot's id once it exists, for the colour a bot without one is given.
    let bot: String
    let name: String
    @Binding var avatar: String
    @Binding var color: String
    /// The way to a face shown now.
    @Binding var way: Way
    let api: Api
    /// A photo picked here and not saved yet, as the `data:` URL it is sent as; it wins over the face picked.
    @Binding var photo: String?
    @State private var item: PhotosPickerItem?
    @State private var problem: String?
    @State private var described = ""
    /// A drawing is on its way: one at a time, as each is paid for.
    @State private var drawing = false
    /// The picture shown now was drawn here.
    @State private var drawn = false

    var body: some View {
        PageSection {
            BotAvatar(id: bot, name: name, avatar: photo ?? avatar, color: color.isEmpty ? nil : color, size: 96)
                .frame(maxWidth: .infinity)
                .padding(.top, 16)
            PhotosPicker(selection: $item, matching: .images, photoLibrary: .shared()) {
                Text("Choose photo").font(.system(size: 15, weight: .medium))
            }
            .frame(maxWidth: .infinity)
            .padding(.top, 8)
            .onChange(of: item) {
                guard let picked = item else { return }
                item = nil
                Task { await choose(picked) }
            }
            if let problem {
                Text(problem).font(.system(size: 13)).foregroundStyle(Palette.mutedText)
                    .frame(maxWidth: .infinity).padding(.top, 4)
            }
            Picker(String(localized: "Avatar"), selection: $way) {
                Text("Avatar").tag(Way.figure)
                Text("Shape").tag(Way.shape)
                Text("Emoji").tag(Way.emoji)
                Text("Describe").tag(Way.describe)
            }
            .pickerStyle(.segmented)
            .labelsHidden()
            .padding(12)
            switch way {
            case .figure: grid(mascots.map(\.id))
            case .shape:
                grid(faces.map(\.id))
                // A figure keeps its own colour, so the colours are offered with the shapes only.
                RowDivider()
                swatches.padding(.vertical, 6)
            case .emoji:
                emojiGrid
                RowDivider()
                TextRow(title: String(localized: "Or write one"), text: Binding { photo == nil && Self.isEmoji(avatar) ? avatar : "" } set: { typed in
                    // The last one written stays, so another can be typed over it without deleting first.
                    guard let last = typed.typed.last.map(String.init) else { return }
                    photo = nil
                    avatar = last
                })
            case .describe: describing
            }
        }
    }

    var emojiGrid: some View {
        LazyVGrid(columns: [GridItem(.adaptive(minimum: 44, maximum: 60), spacing: 6)], spacing: 6) {
            ForEach(Self.emoji, id: \.self) { one in
                let on = photo == nil && avatar == one
                Button { photo = nil; avatar = one } label: {
                    Text(verbatim: one).font(.system(size: 28))
                        .frame(maxWidth: .infinity, minHeight: 48)
                        .background(on ? Palette.accent : .clear, in: RoundedRectangle(cornerRadius: 12))
                        .overlay(RoundedRectangle(cornerRadius: 12).stroke(on ? Palette.outline : .clear, lineWidth: 2))
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityLabel(Text(verbatim: one))
                .accessibilityAddTraits(on ? .isSelected : [])
            }
        }
        .padding(.horizontal, 12)
        .padding(.bottom, 12)
    }

    /// A picture made from the person's words, shown above until Save.
    @ViewBuilder var describing: some View {
        VStack(alignment: .leading, spacing: 10) {
            TextField(String(localized: "E.g. an orange fox with round glasses, flat colours"), text: $described, axis: .vertical)
                .font(.system(size: 17)).foregroundStyle(Palette.foreground).lineLimit(2...5)
            Button(action: draw) {
                if drawing { Text("Drawing…") } else if drawn, photo != nil { Text("Draw again") } else { Text("Draw") }
            }
            .buttonStyle(SoftButton())
            .disabled(drawing || described.typed.isEmpty)
            Text(drawn && photo != nil ? "Saving makes this picture the bot's face." : "Drawn with your own key saved under AI services (OpenAI, xAI or Google Gemini); each drawing is paid for.")
                .font(.system(size: 13)).foregroundStyle(Palette.mutedText)
        }
        .padding(.horizontal, 16)
        .padding(.bottom, 16)
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    func draw() {
        guard !drawing else { return }
        drawing = true
        problem = nil
        Task {
            do {
                let made = try await api.drawBotPicture(described.typed)
                if !made.isEmpty { photo = made; drawn = true }
            } catch {
                problem = error.localizedDescription
            }
            drawing = false
        }
    }

    /// The face picked now: a retired figure shows as the one that took its place.
    var picked: String? {
        guard photo == nil else { return nil }
        let own = avatar.trimmingCharacters(in: .whitespacesAndNewlines)
        guard own.hasPrefix("object:") else { return nil }
        let id = String(own.dropFirst("object:".count))
        return mascot(id)?.id ?? id
    }

    /// The colour the drawn shapes are shown in.
    var shapeColor: String { color.isEmpty ? botHex(id: bot, color: nil) : color }

    /// Faces to pick from: a figure shows its picture, a drawn shape its outline in the bot's colour.
    func grid(_ ids: [String]) -> some View {
        LazyVGrid(columns: [GridItem(.adaptive(minimum: 50, maximum: 64), spacing: 6)], spacing: 6) {
            ForEach(ids, id: \.self) { id in
                let on = picked == id
                Button { choose(id) } label: {
                    Group {
                        if let figure = mascotPicture(id) {
                            Image(uiImage: figure).resizable().scaledToFit()
                        } else if let face = faces.first(where: { $0.id == id }) {
                            FaceView(face: face, color: Color(hex: shapeColor))
                        }
                    }
                    .frame(width: 42, height: 42)
                    .frame(maxWidth: .infinity, minHeight: 52)
                    .background(on ? Palette.accent : .clear, in: RoundedRectangle(cornerRadius: 12))
                    .overlay(RoundedRectangle(cornerRadius: 12).stroke(on ? Palette.outline : .clear, lineWidth: 2))
                    .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityLabel(Text("Shape: \(id)"))
                .accessibilityAddTraits(on ? .isSelected : [])
            }
        }
        .padding(.horizontal, 12)
        .padding(.bottom, 12)
    }

    /// A figure brings its colour, saved with the bot for an app that draws its colour without knowing the figure; a
    /// drawn shape keeps the colour the bot has.
    func choose(_ id: String) {
        photo = nil
        avatar = "object:\(id)"
        if let figure = mascot(id) { color = figure.color }
    }

    /// A photo from the library, made the square the server keeps so no more than that is sent.
    func choose(_ picked: PhotosPickerItem) async {
        problem = nil
        guard let data = try? await picked.loadTransferable(type: Data.self), let image = UIImage(data: data),
              let png = squarePicture(image) else {
            problem = String(localized: "The photo could not be read.")
            return
        }
        photo = pngDataURL(png)
    }

    var swatches: some View {
        let chosen = shapeColor
        return ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 12) {
                ForEach(botColors, id: \.self) { hex in
                    Button { color = hex } label: {
                        Circle().fill(Color(hex: hex)).frame(width: 36, height: 36)
                            .overlay { if hex.lowercased() == chosen.lowercased() { Glyph.check.image(18).foregroundStyle(.white) } }
                            .frame(width: 44, height: 44)
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel(Text(verbatim: hex))
                    .accessibilityAddTraits(hex.lowercased() == chosen.lowercased() ? .isSelected : [])
                }
            }
            .padding(.horizontal, 12)
        }
    }
}

/// The side of the square a bot's picture is sent as, which the server keeps it at too.
private let pictureSide: CGFloat = 256

/// A picture cut to a square from its middle and made `pictureSide` pixels wide, as a PNG, as the desktop sends one.
func squarePicture(_ image: UIImage) -> Data? {
    let size = image.size
    guard size.width > 0, size.height > 0 else { return nil }
    let scale = pictureSide / min(size.width, size.height)
    let drawn = CGSize(width: size.width * scale, height: size.height * scale)
    let format = UIGraphicsImageRendererFormat()
    format.scale = 1
    format.opaque = false
    let square = UIGraphicsImageRenderer(size: CGSize(width: pictureSide, height: pictureSide), format: format).image { _ in
        image.draw(in: CGRect(x: (pictureSide - drawn.width) / 2, y: (pictureSide - drawn.height) / 2, width: drawn.width, height: drawn.height))
    }
    return square.pngData()
}
