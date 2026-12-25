import QuickLook
import SwiftUI

extension View {
    /// Shows the file at `file` over the whole screen while there is one, and sets it to nil once it is closed.
    func filePreview(_ file: Binding<URL?>) -> some View {
        fullScreenCover(item: Binding(get: { file.wrappedValue.map(ShownFile.init) }, set: { file.wrappedValue = $0?.url })) {
            FilePreview(file: $0.url)
        }
    }
}

private struct ShownFile: Identifiable {
    let url: URL
    var id: URL { url }
}

/// A file drawn by Quick Look under a bar of the app's own. Quick Look's bar, with the only way out in it, hides itself
/// once a picture has loaded and returns only when the picture is tapped, so a person who did not know that had to end
/// the app. This one stays.
private struct FilePreview: View {
    let file: URL
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        VStack(spacing: 0) {
            HStack(spacing: 0) {
                Text(verbatim: file.lastPathComponent)
                    .font(.system(size: 16, weight: .semibold))
                    .foregroundStyle(Palette.foreground)
                    .lineLimit(1)
                    .truncationMode(.middle)
                    .frame(maxWidth: .infinity, alignment: .leading)
                ShareLink(item: file)
                    .labelStyle(.iconOnly)
                    .font(.system(size: 18))
                    .frame(width: 44, height: 44)
                    .contentShape(Rectangle())
                Button("Close", glyph: .x) { dismiss() }
                    .labelStyle(.iconOnly)
                    .frame(width: 44, height: 44)
                    .contentShape(Rectangle())
            }
            .foregroundStyle(Palette.foreground)
            .padding(.leading, 16)
            .padding(.trailing, 6)
            QuickLookFile(file: file).ignoresSafeArea(edges: .bottom)
        }
        .background { Palette.background.ignoresSafeArea() }
        .accessibilityAction(.escape) { dismiss() }
    }
}

/// Quick Look's drawing of one file. Outside a navigation controller it brings no bar.
private struct QuickLookFile: UIViewControllerRepresentable {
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
