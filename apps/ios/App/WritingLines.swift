import OrbKit
import SwiftUI

/// The file the open chat's bot is writing, over the message field while it writes it: its name and how many lines there
/// are so far. A tap shows the last of them; whether they show is kept for the next file.
struct WritingLines: View {
    let writing: ServerMsgWriting
    @AppStorage("writing.open") private var open = false

    /// How many lines it has room for, the same from the first on so the chat does not move with each.
    private static let room = 6

    var body: some View {
        VStack(spacing: 0) {
            Button { open.toggle() } label: {
                HStack(spacing: 8) {
                    Glyph.file.image(14).foregroundStyle(Palette.mutedText)
                    Text(verbatim: name)
                        .font(.system(size: 15, weight: .medium))
                        .foregroundStyle(Palette.foreground)
                        .lineLimit(1)
                        .truncationMode(.middle)
                    Text("\(Int(writing.lines)) lines")
                        .font(.system(size: 14))
                        .foregroundStyle(Palette.mutedText)
                        .fixedSize()
                        .frame(maxWidth: .infinity, alignment: .leading)
                    (open ? Glyph.chevronDown : Glyph.chevronUp).image(14).foregroundStyle(Palette.mutedText)
                }
                .padding(.horizontal, 12)
                .frame(minHeight: 40)
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            .accessibilityHint(open ? Text("Hide what is being written") : Text("Show what is being written"))
            if open {
                Text(verbatim: last)
                    .font(.system(size: 12, design: .monospaced))
                    .foregroundStyle(Palette.mutedText)
                    .lineLimit(Self.room, reservesSpace: true)
                    .frame(maxWidth: .infinity, alignment: .topLeading)
                    .padding(.horizontal, 12)
                    .padding(.bottom, 8)
            }
        }
        .padding(.vertical, 2)
        .background(Palette.card, in: RoundedRectangle(cornerRadius: 12))
        .overlay(RoundedRectangle(cornerRadius: 12).stroke(Palette.border, lineWidth: 1))
        .padding(.horizontal, 12)
        .padding(.bottom, 6)
    }

    private var name: String {
        writing.path.split(whereSeparator: { $0 == "/" || $0 == "\\" }).last.map(String.init) ?? writing.path
    }

    /// The last lines, each cut to what fits on one, so a long one does not push the others out.
    private var last: String {
        writing.text.split(separator: "\n", omittingEmptySubsequences: false).suffix(Self.room).map { String($0.prefix(48)) }.joined(separator: "\n")
    }
}
