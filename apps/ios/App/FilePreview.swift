import OrbKit
import QuickLook
import SwiftUI

extension View {
    /// Shows the file at `file` over the whole screen while there is one, and sets it to nil once it is closed. With an
    /// `api`, a workbook shown in a chat can have its cells changed; `source` is the file's id on the server.
    func filePreview(_ file: Binding<URL?>, api: Api? = nil, source: String? = nil) -> some View {
        fullScreenCover(item: Binding(get: { file.wrappedValue.map(ShownFile.init) }, set: { file.wrappedValue = $0?.url })) {
            FilePreview(file: $0.url, api: api, source: source)
        }
    }
}

private struct ShownFile: Identifiable {
    let url: URL
    var id: URL { url }
}

/// A file drawn by Quick Look, or as a page when it is Markdown, under a bar of the app's own. Quick Look's bar, with the
/// only way out in it, hides itself once a picture has loaded and returns only when the picture is tapped, so a person
/// who did not know that had to end the app. This one stays.
private struct FilePreview: View {
    let file: URL
    let api: Api?
    let source: String?
    @State private var changing = false
    @Environment(\.dismiss) private var dismiss
    @Environment(\.attachesChanged) private var attachesChanged

    var body: some View {
        VStack(spacing: 0) {
            PreviewBar(name: file.lastPathComponent, file: file) {
                if api != nil, attachesChanged != nil, Workbook.changes(file.lastPathComponent) {
                    IconButton(symbol: .pencil, label: "Change the cells") { changing = true }
                }
            }
            if DocumentPreview.draws(file) {
                DocumentPreview(file: file)
            } else {
                QuickLookFile(file: file).ignoresSafeArea(edges: .bottom)
            }
        }
        .background { Palette.background.ignoresSafeArea() }
        .accessibilityAction(.escape) { dismiss() }
        .fullScreenCover(isPresented: $changing) {
            if let api {
                SheetEditor(api: api, file: file, source: source) { copy in
                    attachesChanged?(copy)
                    dismiss()
                }
            }
        }
    }
}

/// The bar over a file shown whole: its name, what can be done with it, sharing and the way out.
struct PreviewBar<Actions: View>: View {
    let name: String
    /// What is shared; none while it is still being fetched.
    let file: URL?
    @ViewBuilder let actions: Actions
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        HStack(spacing: 0) {
            Text(verbatim: name)
                .font(.system(size: 16, weight: .semibold))
                .foregroundStyle(Palette.foreground)
                .lineLimit(1)
                .truncationMode(.middle)
                .frame(maxWidth: .infinity, alignment: .leading)
            actions
            if let file {
                ShareLink(item: file)
                    .labelStyle(.iconOnly)
                    .font(.system(size: 18))
                    .frame(width: 44, height: 44)
                    .contentShape(Rectangle())
            }
            Button("Close", glyph: .x) { dismiss() }
                .labelStyle(.iconOnly)
                .frame(width: 44, height: 44)
                .contentShape(Rectangle())
        }
        .foregroundStyle(Palette.foreground)
        .padding(.leading, 16)
        .padding(.trailing, 6)
    }
}

/// Quick Look's drawing of one file. Outside a navigation controller it brings no bar.
struct QuickLookFile: UIViewControllerRepresentable {
    let file: URL

    func makeCoordinator() -> Source { Source(file) }

    func makeUIViewController(context: Context) -> QLPreviewController {
        let preview = QLPreviewController()
        preview.dataSource = context.coordinator
        return preview
    }

    func updateUIViewController(_ preview: QLPreviewController, context: Context) {}

    final class Source: NSObject, QLPreviewControllerDataSource {
        let file: URL

        init(_ file: URL) { self.file = file }

        func numberOfPreviewItems(in controller: QLPreviewController) -> Int { 1 }
        func previewController(_ controller: QLPreviewController, previewItemAt index: Int) -> any QLPreviewItem { file as NSURL }
    }
}
