import OrbKit
import SwiftUI

/// The card of a page a bot made: it opens over the chat and keeps what is entered in it, and it can be saved among
/// the person's apps, where it stays when the chat has moved on.
struct PageCard: View {
    let page: CardSpecPage
    let api: Api
    /// None until the server said.
    @State private var saved: Bool?
    @State private var opened: OpenedPage?
    @State private var busy = false
    @State private var problem: String?

    var body: some View {
        VStack(alignment: .leading, spacing: 12) {
            HStack(spacing: 12) {
                Glyph.layoutGrid.image(22).foregroundStyle(Palette.foreground)
                    .frame(width: 40, height: 40)
                    .background(Palette.muted, in: RoundedRectangle(cornerRadius: 12))
                VStack(alignment: .leading, spacing: 2) {
                    Text(page.title).font(.system(size: 17, weight: .semibold))
                    Text("A page made for you. It opens here and keeps what you enter.").font(.system(size: 14)).foregroundStyle(Palette.mutedText)
                }
            }
            HStack {
                // A key of its own: "Open" also says that something is not shut, another word in many languages.
                Button(String(localized: "page.open", defaultValue: "Open"), action: open).buttonStyle(PrimaryButton())
                if saved == true {
                    Label(String(localized: "In your Apps"), glyph: .check).font(.system(size: 15)).fixedSize().foregroundStyle(Palette.mutedText)
                } else if saved == false {
                    Button(String(localized: "Save to Apps"), action: save).buttonStyle(SoftButton()).fixedSize().disabled(busy)
                }
            }
            if let problem { Text(problem).font(.system(size: 15)).foregroundStyle(Palette.destructive) }
        }
        .task { saved = (try? await api.pageApps()).map { apps in apps.contains { $0.id == page.app && $0.savedAt != nil } } }
        .fullScreenCover(item: $opened) { PageAppScreen(page: $0) }
    }

    func open() {
        attempt({ problem = $0 }) { opened = OpenedPage(id: page.app, name: page.title, url: try await api.pageURL(link: page.link)) }
    }

    func save() {
        busy = true
        attempt({ (busy, problem) = (false, $0) }) { saved = try await api.savePageApp(page.app).savedAt != nil }
    }
}
