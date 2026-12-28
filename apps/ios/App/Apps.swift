import OrbKit
import SwiftUI
import WebKit

/// Uygulamalar: the pages the person's bots made and the person saved, as icons on a grid. Each opens on its own,
/// without its chat, and stays when its bot is deleted.
struct AppsView: View {
    let store: ChatStore
    let api: Api
    @State private var apps: [PageApp]?
    @State private var problem: String?
    @State private var find = ""
    @State private var opened: OpenedPage?
    @State private var deleting: PageApp?

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 16) {
                PartIntro(text: String(localized: "Apps your bots made for you. They open on their own, without the chat, and stay when a bot is deleted."))
                if let problem { PartNote(text: problem, problem: true) }
                if let apps {
                    if apps.count > 8 { SearchBox(prompt: String(localized: "Search apps"), text: $find) }
                    let shown = shownApps(apps)
                    if apps.isEmpty {
                        VStack(spacing: 10) {
                            Glyph.layoutGrid.image(34).foregroundStyle(Palette.mutedText)
                            Text("No saved apps yet").font(.system(size: 16)).foregroundStyle(Palette.mutedText)
                        }
                        .frame(maxWidth: .infinity)
                        .padding(32)
                    } else if shown.isEmpty {
                        PartNote(text: String(localized: "No app matches this search."))
                    } else {
                        LazyVGrid(columns: [GridItem(.adaptive(minimum: 92), spacing: 0, alignment: .top)], spacing: 8) {
                            ForEach(shown, id: \.id) { cell($0) }
                        }
                    }
                } else if problem == nil {
                    PartNote(text: String(localized: "Loading…"))
                }
            }
            .padding(16)
            .padding(.bottom, 24)
        }
        .background(Palette.background)
        .pageBar(String(localized: "Apps"))
        .refreshable { await load() }
        .task { await load() }
        .fullScreenCover(item: $opened) { page in
            PageAppScreen(page: page)
        }
        .confirmationDialog(String(localized: "Delete the app?"), isPresented: Binding(get: { deleting != nil }, set: { if !$0 { deleting = nil } }), titleVisibility: .visible, presenting: deleting) { app in
            Button(String(localized: "Delete for good"), role: .destructive) { delete(app) }
        } message: { app in
            Text("\(app.name) and what it keeps are deleted. This cannot be undone.")
        }
    }

    /// The saved apps by name, in the language's order, narrowed by the search.
    func shownApps(_ apps: [PageApp]) -> [PageApp] {
        let typed = find.trimmingCharacters(in: .whitespaces)
        return apps
            .filter { typed.isEmpty || holds($0.name, typed: typed) }
            .sorted { $0.name.localizedStandardCompare($1.name) == .orderedAscending }
    }

    func cell(_ app: PageApp) -> some View {
        let bot = app.bot.flatMap { id in store.bots.first { $0.id == id } }
        return Button { open(app) } label: {
            VStack(spacing: 8) {
                AppMark(app: app, bot: bot, size: 60)
                Text(app.name)
                    .font(.system(size: 13))
                    .foregroundStyle(Palette.foreground)
                    .multilineTextAlignment(.center)
                    .lineLimit(2)
            }
            .padding(.horizontal, 4)
            .padding(.vertical, 10)
            .frame(maxWidth: .infinity)
            .contentShape(RoundedRectangle(cornerRadius: 16))
        }
        .buttonStyle(Pressed(shape: RoundedRectangle(cornerRadius: 16)))
        .contextMenu {
            if let bot {
                Text("By \(bot.name)")
            }
            Button(String(localized: "Delete for good"), glyph: .trash, role: .destructive) { deleting = app }
        }
    }

    func load() async {
        do {
            apps = try await api.pageApps().filter { $0.savedAt != nil }
            problem = nil
        } catch {
            if !Task.isCancelled { problem = error.localizedDescription }
        }
    }

    func open(_ app: PageApp) {
        Task {
            do {
                opened = OpenedPage(id: app.id, name: app.name, url: try await api.pageURL(app))
            } catch {
                problem = error.localizedDescription
            }
        }
    }

    func delete(_ app: PageApp) {
        Task {
            do {
                try await api.deletePageApp(app.id)
                apps?.removeAll { $0.id == app.id }
            } catch {
                problem = error.localizedDescription
            }
        }
    }
}

struct OpenedPage: Identifiable {
    let id: String
    let name: String
    let url: URL
}

/// An app's icon: the picture its bot drew, else its name's first letter on its bot's colour.
struct AppMark: View {
    let app: PageApp
    let bot: Bot?
    let size: CGFloat

    var body: some View {
        let shape = RoundedRectangle(cornerRadius: size * 0.26)
        Group {
            if let svg = app.icon, !svg.isEmpty {
                SVGPicture(svg: svg)
            } else {
                Text(app.name.trimmingCharacters(in: .whitespaces).first.map { String($0).uppercased() } ?? "?")
                    .font(.system(size: size * 0.42, weight: .semibold))
                    .foregroundStyle(.white)
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                    .background(bot.map { Color(hex: botHex(id: $0.id, color: $0.color, avatar: $0.avatar)) } ?? Palette.brand)
            }
        }
        .frame(width: size, height: size)
        .clipShape(shape)
        .accessibilityHidden(true)
    }
}

/// SVG markup drawn to fill its frame. The markup is a bot's, so the view runs no script and loads nothing.
struct SVGPicture: UIViewRepresentable {
    let svg: String

    func makeUIView(context: Context) -> WKWebView {
        let config = WKWebViewConfiguration()
        config.defaultWebpagePreferences.allowsContentJavaScript = false
        let view = WKWebView(frame: .zero, configuration: config)
        view.isOpaque = false
        view.backgroundColor = .clear
        view.scrollView.isScrollEnabled = false
        view.isUserInteractionEnabled = false
        return view
    }

    func updateUIView(_ view: WKWebView, context: Context) {
        let page = """
        <!doctype html><html><head><meta name="viewport" content="width=device-width,initial-scale=1">
        <meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'; img-src data:">
        <style>html,body{margin:0;height:100%;background:transparent}svg{width:100%;height:100%;display:block}</style>
        </head><body>\(svg)</body></html>
        """
        view.loadHTMLString(page, baseURL: nil)
    }
}

/// An app opened on the whole screen, with its name and a close button above it.
struct PageAppScreen: View {
    let page: OpenedPage
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            PageWeb(url: page.url)
                .ignoresSafeArea(edges: .bottom)
                .navigationTitle(page.name)
                .navigationBarTitleDisplayMode(.inline)
                .toolbar {
                    ToolbarItem(placement: .cancellationAction) { Button("Close") { dismiss() } }
                }
        }
    }
}

struct PageWeb: UIViewRepresentable {
    let url: URL

    func makeUIView(context: Context) -> WKWebView {
        let view = WKWebView()
        view.load(URLRequest(url: url))
        return view
    }

    func updateUIView(_ view: WKWebView, context: Context) {}
}
