import OrbKit
import PhotosUI
import SwiftUI
import UIKit

/// The face as it will look, above the ways to give it one: a photo, a figure, or a drawn shape and its colour. A photo
/// picked here waits for Save like everything on the page, and is then given to the bot, which the server keeps once.
/// The desktop's drawing a picture from a description is left to the desktop.
struct FaceCard: View {
    /// The bot's id once it exists, for the colour a bot without one is given.
    let bot: String
    let name: String
    @Binding var avatar: String
    @Binding var color: String
    /// Whether the drawn shapes are shown to pick from, rather than the figures.
    @Binding var shapesShown: Bool
    /// A photo picked here and not saved yet, as the `data:` URL it is sent as; it wins over the face picked.
    @Binding var photo: String?
    @State private var item: PhotosPickerItem?
    @State private var problem: String?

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
            Picker(String(localized: "Avatar"), selection: $shapesShown) {
                Text("Avatar").tag(false)
                Text("Shape").tag(true)
            }
            .pickerStyle(.segmented)
            .labelsHidden()
            .padding(12)
            grid(shapesShown ? faces.map(\.id) : mascots.map(\.id))
            // A figure keeps its own colour, so the colours are offered with the shapes only.
            if shapesShown {
                RowDivider()
                swatches.padding(.vertical, 6)
            }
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
