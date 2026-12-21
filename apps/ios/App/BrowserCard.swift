import OrbKit
import SwiftUI
import UIKit

/// A glance at one bot's browser, kept while the bot browses: the last picture of its page and what the bot does there.
@MainActor @Observable final class BrowserGlance {
    private(set) var picture: UIImage?
    private(set) var doing: String?
    private(set) var tab: BrowserTab?
    /// The server said the bot did something in its browser since the glance was opened.
    private(set) var busy = false
    /// The server does not show this browser here: the bot browses on its computer's desktop, or the server is older.
    private(set) var refused = false
    /// The page is open filling the screen, so its pictures come faster.
    var large = false

    /// How long after one picture the next is asked for. A phone is often on a mobile network, and the small picture
    /// needs no more than a look now and then.
    private var every: Duration { large ? .milliseconds(500) : .seconds(2) }

    func forget() {
        (picture, doing, tab, busy, refused) = (nil, nil, nil, false, false)
    }

    /// Glances until the task is cancelled. The browser may close and open again within a turn, and one still starting
    /// is told to be closed, so a glance that ended is opened again: soon at first, then less often.
    func run(_ api: Api, bot: String) async {
        var wait = 1.0
        while !Task.isCancelled, !refused {
            let seen = await glance(api, bot: bot)
            doing = nil
            wait = seen ? 1 : min(wait * 2, 20)
            try? await Task.sleep(for: .seconds(wait))
        }
    }

    /// One glance, until it ends; whether a picture came.
    private func glance(_ api: Api, bot: String) async -> Bool {
        guard let line = try? await api.glanceBrowser(bot: bot) else { return false }
        var seen = false, watching = false
        var asking: Task<Void, Never>?
        defer {
            asking?.cancel()
            line.close()
        }
        await withTaskCancellationHandler {
            do {
                while !Task.isCancelled {
                    switch try await line.receive() {
                    case .picture(let jpeg):
                        // A server that says nothing first knows no glances: it would hand the browser to the person.
                        guard watching else {
                            refused = true
                            return
                        }
                        if let shown = await UIImage(data: jpeg)?.byPreparingForDisplay() { picture = shown }
                        seen = true
                        let every = every
                        asking = Task {
                            try? await Task.sleep(for: every)
                            if !Task.isCancelled { line.askNext() }
                        }
                    case .said(.watching): watching = true
                    case .said(.view(let view)):
                        doing = view.doing
                        if view.doing != nil { busy = true }
                        tab = view.tabs.first { $0.id == view.shown }
                    case .said(.closed): return
                    case .said: break
                    }
                }
            } catch {
                if line.refused { refused = true }
            }
        } onCancel: {
            line.close()
        }
        return seen
    }

    /// What the bot does in its browser, in words.
    static func words(_ tool: String?) -> LocalizedStringKey {
        switch tool {
        case "browser_open", "browser_back": "Opening a page…"
        case "browser_read", "browser_view", "browser_screenshot": "Reading the page…"
        case "browser_click", "browser_hover", "browser_drag": "Clicking…"
        case "browser_type": "Typing…"
        default: "Working in the browser…"
        }
    }
}

/// The bot's browser over the message field while its turn browses: a small picture of the page and what the bot does
/// there. A press shows the page filling the screen. It reads the turn's words, so it is a view of its own: the
/// messages are not drawn again with each of them.
struct BrowserCard: View {
    let store: ChatStore
    let api: Api
    let bot: Bot
    @Environment(\.scenePhase) private var scenePhase
    @State private var glance = BrowserGlance()
    @State private var open = false

    private var browsing: Browsing { store.liveOpen ? Browsing.of(store.live?.parts ?? []) : .no }

    private var doing: String? {
        if case .yes(let doing) = browsing { return glance.doing ?? doing }
        return glance.doing
    }

    /// Whether to glance: not while the app is away, where nobody sees it.
    private var watched: Bool {
        guard scenePhase != .background, store.liveOpen else { return false }
        return browsing != .no || glance.busy
    }

    private var shows: Bool {
        guard store.liveOpen, !glance.refused else { return false }
        if case .yes = browsing { return true }
        return glance.busy
    }

    var body: some View {
        VStack(spacing: 0) {
            if shows { card }
        }
        .task(id: watched) {
            if watched { await glance.run(api, bot: bot.id) }
        }
        // The last picture of one turn is not the next one's; the page open filling the screen keeps it.
        .onChange(of: store.liveOpen) { _, now in if now { glance.forget() } }
        .onChange(of: open) { glance.large = open }
        .fullScreenCover(isPresented: $open) {
            BrowserPage(glance: glance, bot: bot, doing: shows ? BrowserGlance.words(doing) : nil)
        }
    }

    private var card: some View {
        Button { open = true } label: {
            HStack(spacing: 12) {
                Group {
                    if let picture = glance.picture {
                        Image(uiImage: picture).resizable().scaledToFill()
                    } else {
                        Glyph.globe.image(18).foregroundStyle(Palette.mutedText)
                    }
                }
                .frame(width: 80, height: 50)
                .background(Palette.muted)
                .clipShape(RoundedRectangle(cornerRadius: 8))
                .overlay(RoundedRectangle(cornerRadius: 8).stroke(Palette.success, lineWidth: 1.5))
                VStack(alignment: .leading, spacing: 2) {
                    Text(verbatim: pageName(glance.tab) ?? String(localized: "Browser"))
                        .font(.system(size: 15, weight: .medium))
                        .foregroundStyle(Palette.foreground)
                        .lineLimit(1)
                    HStack(spacing: 6) {
                        Circle().fill(Palette.success).frame(width: 8, height: 8)
                        Text(BrowserGlance.words(doing)).font(.system(size: 14)).foregroundStyle(Palette.mutedText).lineLimit(1)
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                Glyph.chevronRight.image(16).foregroundStyle(Palette.mutedText)
            }
            .padding(8)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
        .background(Palette.card, in: RoundedRectangle(cornerRadius: 12))
        .overlay(RoundedRectangle(cornerRadius: 12).stroke(Palette.border, lineWidth: 1))
        .padding(.horizontal, 12)
        .padding(.bottom, 6)
        .accessibilityElement(children: .combine)
        .accessibilityHint(Text("Open the bot's browser"))
    }
}

/// A page's title, else its address; none for a page with neither.
private func pageName(_ tab: BrowserTab?) -> String? {
    guard let tab else { return nil }
    let title = tab.title.trimmingCharacters(in: .whitespacesAndNewlines)
    if !title.isEmpty, title != "about:blank" { return title }
    return tab.url.isEmpty || tab.url == "about:blank" ? nil : tab.url
}

/// The page the bot is on, filling the screen as it changes. It is only watched: two fingers bring a part of it closer,
/// and nothing reaches the page.
struct BrowserPage: View {
    let glance: BrowserGlance
    let bot: Bot
    /// What the bot does there, or none once it is done.
    let doing: LocalizedStringKey?
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        VStack(spacing: 0) {
            HStack(spacing: 10) {
                VStack(alignment: .leading, spacing: 2) {
                    Text(verbatim: pageName(glance.tab) ?? bot.name)
                        .font(.system(size: 16, weight: .semibold))
                        .foregroundStyle(Palette.foreground)
                    if let url = glance.tab?.url, !url.isEmpty, url != "about:blank" {
                        Text(verbatim: url).font(.system(size: 13)).foregroundStyle(Palette.mutedText)
                    }
                }
                .lineLimit(1)
                .frame(maxWidth: .infinity, alignment: .leading)
                Button("Close", glyph: .x) { dismiss() }
                    .labelStyle(.iconOnly)
                    .foregroundStyle(Palette.foreground)
                    .frame(width: 44, height: 44)
            }
            .padding(.leading, 16)
            .padding(.trailing, 6)
            Group {
                if let picture = glance.picture {
                    ZoomedPicture(picture: picture)
                        .accessibilityLabel(Text(verbatim: pageName(glance.tab) ?? String(localized: "Browser")))
                } else {
                    ProgressView()
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .background(Palette.muted)
            HStack(spacing: 8) {
                Circle().fill(doing == nil ? Palette.mutedText : Palette.success).frame(width: 8, height: 8)
                Text(doing ?? "The bot is not using the browser now")
                    .font(.system(size: 15))
                    .foregroundStyle(Palette.mutedText)
                    .frame(maxWidth: .infinity, alignment: .leading)
            }
            .padding(16)
        }
        .background { Palette.background.ignoresSafeArea() }
    }
}

/// A picture that two fingers bring closer and one moves; a new one takes its place without losing where the person is.
private struct ZoomedPicture: UIViewRepresentable {
    let picture: UIImage

    func makeUIView(context: Context) -> ZoomView { ZoomView() }
    func updateUIView(_ view: ZoomView, context: Context) { view.show(picture) }

    final class ZoomView: UIScrollView, UIScrollViewDelegate {
        private let image = UIImageView()
        private var fitted = CGSize.zero

        init() {
            super.init(frame: .zero)
            delegate = self
            maximumZoomScale = 5
            showsHorizontalScrollIndicator = false
            showsVerticalScrollIndicator = false
            contentInsetAdjustmentBehavior = .never
            image.contentMode = .scaleAspectFit
            addSubview(image)
            let twice = UITapGestureRecognizer(target: self, action: #selector(tapped))
            twice.numberOfTapsRequired = 2
            addGestureRecognizer(twice)
        }

        @available(*, unavailable) required init?(coder: NSCoder) { nil }

        func show(_ picture: UIImage) {
            let other = image.image?.size != picture.size
            image.image = picture
            if other { fitted = .zero; setNeedsLayout() }
        }

        override func layoutSubviews() {
            super.layoutSubviews()
            // Laid out again only when the room or the picture's shape changes: a scroll lays out as well.
            if fitted != bounds.size, let size = image.image?.size, size.width > 0, bounds.width > 0 {
                fitted = bounds.size
                zoomScale = 1
                let scale = min(bounds.width / size.width, bounds.height / size.height)
                image.frame = CGRect(x: 0, y: 0, width: size.width * scale, height: size.height * scale)
                contentSize = image.frame.size
            }
            center()
        }

        /// What is smaller than the room stands in its middle.
        private func center() {
            let x = max(0, (bounds.width - contentSize.width) / 2), y = max(0, (bounds.height - contentSize.height) / 2)
            let inset = UIEdgeInsets(top: y, left: x, bottom: y, right: x)
            if contentInset != inset { contentInset = inset }
        }

        func viewForZooming(in scrollView: UIScrollView) -> UIView? { image }
        func scrollViewDidZoom(_ scrollView: UIScrollView) { center() }

        @objc private func tapped(_ tap: UITapGestureRecognizer) {
            if zoomScale > 1 { return setZoomScale(1, animated: true) }
            let at = tap.location(in: image)
            let size = CGSize(width: bounds.width / 2.5, height: bounds.height / 2.5)
            zoom(to: CGRect(x: at.x - size.width / 2, y: at.y - size.height / 2, width: size.width, height: size.height), animated: true)
        }
    }
}
