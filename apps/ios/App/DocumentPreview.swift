import OrbKit
import SwiftUI

/// A Markdown file drawn as the page it describes. Quick Look shows one as it is written, and on a phone's width a
/// table of pipes and links with their addresses cannot be read. One that cannot be drawn so is still left to Quick
/// Look.
struct DocumentPreview: View {
    let file: URL
    @State private var blocks: [DocumentBlock]?
    @State private var unread = false

    /// Whether a file is Markdown, by its name.
    static func draws(_ file: URL) -> Bool { ["md", "markdown"].contains(file.pathExtension.lowercased()) }

    var body: some View {
        Group {
            if let blocks {
                page(blocks)
            } else if unread {
                QuickLookFile(file: file).ignoresSafeArea(edges: .bottom)
            } else {
                ProgressView().frame(maxWidth: .infinity, maxHeight: .infinity)
            }
        }
        .task(id: file) {
            let file = file
            // Away from the main thread, as a long file takes a while to read.
            let read = await Task.detached { documentBlocks(at: file) }.value
            guard !Task.isCancelled else { return }
            (blocks, unread) = (read, read == nil)
        }
    }

    func page(_ blocks: [DocumentBlock]) -> some View {
        ScrollView {
            // Drawn as they come into view: a report can hold hundreds of parts.
            LazyVStack(alignment: .leading, spacing: 12) {
                ForEach(Array(blocks.enumerated()), id: \.offset) { at, block in
                    part(block, first: at == 0).frame(maxWidth: .infinity, alignment: .leading)
                }
            }
            .padding(.horizontal, 16)
            .padding(.top, 8)
            .padding(.bottom, 24)
        }
        .font(.system(size: 16))
        .foregroundStyle(Palette.foreground)
        .textSelection(.enabled)
        // The chat's own way to open links would show a page under this one.
        .environment(\.openURL, OpenURLAction { url in
            guard case .web(let address) = replyLink(url) else { return .discarded }
            return .systemAction(address)
        })
    }

    @ViewBuilder func part(_ block: DocumentBlock, first: Bool) -> some View {
        switch block {
        case .heading(let level, let words):
            Text(documentWords(words))
                .font(.system(size: Self.size(level), weight: .semibold))
                .padding(.top, first ? 0 : 8)
                .accessibilityAddTraits(.isHeader)
        case .words(let words): Text(documentWords(words))
        case .code(let code):
            ScrollView(.horizontal, showsIndicators: false) {
                Text(verbatim: code).font(.system(size: 14, design: .monospaced)).padding(12)
            }
            .background(Palette.muted, in: RoundedRectangle(cornerRadius: 12))
        case .rule: Rectangle().fill(Palette.outline).frame(height: 1)
        case .table(let table): WordTableView(table: table, read: documentWords)
        case .quote(let words): WordQuoteView(text: words, read: documentWords)
        }
    }

    static func size(_ level: Int) -> CGFloat {
        switch level {
        case 1: 24
        case 2: 20
        case 3: 18
        default: 16
        }
    }
}
