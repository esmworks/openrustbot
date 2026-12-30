import OrbKit
import SwiftUI
import UIKit

/// One open screen of a bot's computer: its pictures, whether they come, and the hold of its mouse and keyboard. The
/// server knows the phone by `viewer`, and gives the computer back to the bot when this screen closes.
@MainActor @Observable final class ComputerDesk {
    enum Link { case connecting, live, lost }

    private(set) var link = Link.connecting
    private(set) var picture: UIImage?
    /// A wake or a change of hands is on its way.
    private(set) var pending = false
    var problem: String?
    let viewer = "phone-" + UUID().uuidString.lowercased()
    @ObservationIgnored private var line: ComputerLine?
    @ObservationIgnored private var took = false

    /// The least time between two screens opened again on their own, so one that keeps dropping is not opened in a loop.
    private static let reopenEvery = Duration.seconds(30)

    /// Shows the screen until the task is cancelled or the computer sleeps. A screen also drops when its computer goes
    /// to sleep, and the feed's word of that can come late, so the server is asked before the drop is shown.
    func watch(_ api: Api, bot: String, store: ChatStore, every: Duration = .zero) async {
        var reopened: ContinuousClock.Instant?
        link = .connecting
        while !Task.isCancelled {
            await show(api, bot: bot, every: every)
            guard !Task.isCancelled else { return }
            let wasLive = link == .live
            if wasLive { link = .connecting }
            try? await Task.sleep(for: .seconds(1))
            if let state = try? await api.computer(of: bot) { store.heard(computer: state) }
            guard !Task.isCancelled, store.computers[bot]?.showsScreen == true else { return }
            guard wasLive, reopened.map({ $0.duration(to: .now) >= Self.reopenEvery }) ?? true else {
                link = .lost
                return
            }
            reopened = .now
        }
    }

    private func show(_ api: Api, bot: String, every: Duration) async {
        guard let line = try? await api.openScreen(of: bot, viewer: viewer) else { return }
        self.line = line
        defer {
            line.close()
            self.line = nil
        }
        await withTaskCancellationHandler {
            try? await line.run(every: every) { [weak self] image in await self?.shown(image) }
        } onCancel: {
            line.close()
        }
    }

    private func shown(_ image: CGImage) {
        picture = UIImage(cgImage: image)
        link = .live
    }

    func send(_ input: Data) { line?.send(input) }

    func wake(_ api: Api, bot: String, store: ChatStore) async {
        pending = true
        defer { pending = false }
        do {
            store.heard(computer: try await api.wakeComputer(of: bot))
            problem = nil
        } catch {
            problem = String(localized: "The computer could not be woken: \(error.localizedDescription)")
        }
    }

    func hold(_ on: Bool, _ api: Api, bot: String, store: ChatStore) async {
        pending = true
        defer { pending = false }
        do {
            took = on
            store.heard(computer: try await api.controlComputer(of: bot, viewer: viewer, on: on))
            problem = nil
        } catch {
            took = false
            problem = String(localized: "Control could not be changed: \(error.localizedDescription)")
        }
    }

    /// Gives back the control this screen took, as the person leaves it.
    func leave(_ api: Api, bot: String, store: ChatStore) {
        guard took else { return }
        took = false
        let viewer = viewer
        Task { if let state = try? await api.controlComputer(of: bot, viewer: viewer, on: false) { store.heard(computer: state) } }
    }
}

extension ComputerStanding {
    var words: LocalizedStringKey {
        switch self {
        case .asleep: "Asleep"
        case .starting: "Starting…"
        case .preparing: "Preparing…"
        case .idle: "On"
        case .busy: "The bot is using it"
        case .mine: "You have control"
        }
    }

    var color: Color {
        switch self {
        case .asleep, .starting, .preparing: Palette.mutedText
        case .idle: Palette.success
        case .busy: Palette.primary
        case .mine: .orange
        }
    }
}

/// The bot's computer and its browser on its page: what each is doing and a small picture of it. A press opens it
/// filling the screen. A bot with no computer, or on a server that runs none, has only the browser.
struct BotScreensSection: View {
    let store: ChatStore
    let api: Api
    let bot: Bot
    @Environment(\.scenePhase) private var scenePhase
    @State private var available = false
    @State private var desk = ComputerDesk()
    @State private var glance = BrowserGlance()
    @State private var open: Opened?

    private enum Opened: String, Identifiable {
        case computer, browser
        var id: String { rawValue }
    }

    private var state: ComputerState? { store.computers[bot.id] }
    private var standing: ComputerStanding { ComputerStanding(state, viewer: desk.viewer) }
    private var hasComputer: Bool { bot.computer == true && available }
    private var seen: Bool { scenePhase != .background && open == nil }
    private var showsScreen: Bool { seen && hasComputer && state?.showsScreen == true }
    private var works: Bool { store.chats.contains { $0.bot == bot.id && store.isLive($0.id) } }

    var body: some View {
        PageSection(title: hasComputer ? String(localized: "Computer") : String(localized: "Browser")) {
            VStack(spacing: 0) {
                if hasComputer {
                    row(String(localized: "The bot's computer"), Text(words), standing.color, desk.picture.flatMap { showsScreen ? $0 : nil }) { open = .computer }
                    RowDivider()
                }
                row(String(localized: "Open the bot's browser"), browserWords, glance.doing == nil ? nil : Palette.success, glance.picture) { open = .browser }
            }
            .task(id: bot.computer) {
                guard bot.computer == true else { return }
                available = (try? await api.computerStatus())?.available == true
            }
            .task(id: seen && hasComputer && state == nil) {
                guard seen, hasComputer, state == nil, let now = try? await api.computer(of: bot.id) else { return }
                store.heard(computer: now)
            }
            // A small picture needs no more than a look now and then.
            .task(id: showsScreen) { if showsScreen { await desk.watch(api, bot: bot.id, store: store, every: .seconds(2)) } }
            .task(id: seen && works) { if seen, works { await glance.run(api, bot: bot.id) } }
        }
        .fullScreenCover(item: $open) { opened in
            switch opened {
            case .computer: ComputerPage(store: store, api: api, bot: bot) { open = .browser }
            case .browser: BrowserPage(store: store, api: api, bot: bot, first: glance.picture, send: nil) { open = .computer }
            }
        }
    }

    private var words: LocalizedStringKey {
        guard let state, state.status == .running else { return standing.words }
        if !state.desktop { return "This computer has no screen: it is made from an image without a desktop." }
        return desk.link == .lost ? "The screen's connection dropped." : standing.words
    }

    private var browserWords: Text {
        if let doing = glance.doing { return Text(BrowserGlance.words(doing)) }
        if glance.picture != nil { return Text("The bot is not using the browser now") }
        return Text("See the page the bot is on and watch it work. Take it over when the page needs a person; the bot waits until you give it back.")
    }

    private func row(_ name: String, _ words: Text, _ dot: Color?, _ picture: UIImage?, action: @escaping () -> Void) -> some View {
        Button(action: action) {
            HStack(spacing: 12) {
                VStack(alignment: .leading, spacing: 3) {
                    Text(verbatim: name).font(.system(size: 17)).foregroundStyle(Palette.foreground)
                    HStack(spacing: 6) {
                        if let dot { Circle().fill(dot).frame(width: 8, height: 8) }
                        words.font(.system(size: 14)).foregroundStyle(Palette.mutedText).multilineTextAlignment(.leading)
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                if let picture {
                    Image(uiImage: picture).resizable().scaledToFill()
                        .frame(width: 80, height: 50)
                        .clipShape(RoundedRectangle(cornerRadius: 8))
                        .overlay(RoundedRectangle(cornerRadius: 8).stroke(Palette.border, lineWidth: 1))
                }
                Glyph.chevronRight.image(16).foregroundStyle(Palette.mutedText)
            }
            .padding(16)
            .contentShape(Rectangle())
        }
        .buttonStyle(.plain)
    }
}

/// The bot's computer filling the screen: the person wakes it, watches the bot at work on it, and takes its mouse and
/// keyboard to sign in somewhere or to pass a check that asks for a person. The bot's steps on it wait meanwhile.
struct ComputerPage: View {
    let store: ChatStore
    let api: Api
    let bot: Bot
    /// Opens the bot's browser in this page's place, for a computer with no screen.
    let openBrowser: () -> Void
    @Environment(\.dismiss) private var dismiss
    @Environment(\.scenePhase) private var scenePhase
    @State private var desk = ComputerDesk()
    @State private var tries = 0
    @State private var typing = false
    @State private var control = false

    private struct Watch: Equatable { let on: Bool, tries: Int }

    private var state: ComputerState? { store.computers[bot.id] }
    private var standing: ComputerStanding { ComputerStanding(state, viewer: desk.viewer) }
    private var mine: Bool { standing == .mine && desk.link == .live }

    var body: some View {
        VStack(spacing: 0) {
            ScreenHead(title: String(localized: "The bot's computer"), detail: bot.name) { dismiss() }
            Group {
                if state?.showsScreen == true {
                    if desk.link == .live, let picture = desk.picture {
                        RemoteScreen(picture: picture, send: mine ? { desk.send($0) } : nil)
                            .accessibilityLabel(Text("The bot's computer"))
                    } else {
                        ScreenWaiting(lost: desk.link == .lost) { tries += 1 }
                    }
                } else {
                    asleep
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .background(Palette.muted)
            .overlay { if mine { Rectangle().stroke(.orange, lineWidth: 2).allowsHitTesting(false) } }
            if mine, typing { ScreenKeyBar(send: desk.send, control: $control) }
            foot
        }
        .background {
            ScreenKeys(open: $typing) { words in
                desk.send(RfbInput.type(words, control: control))
                control = false
            } delete: {
                desk.send(RfbInput.press(.backspace, control: control))
                control = false
            }
            .frame(width: 1, height: 1)
            .accessibilityHidden(true)
        }
        .background { Palette.background.ignoresSafeArea() }
        .task(id: state == nil) {
            guard state == nil, let now = try? await api.computer(of: bot.id) else { return }
            store.heard(computer: now)
        }
        // A screen is not kept open while the app is away: the server gives the computer back to the bot then.
        .task(id: Watch(on: scenePhase != .background && state?.showsScreen == true, tries: tries)) {
            guard scenePhase != .background, state?.showsScreen == true else { return }
            await desk.watch(api, bot: bot.id, store: store)
        }
        .onChange(of: mine) { _, now in if !now { (typing, control) = (false, false) } }
        .onDisappear { desk.leave(api, bot: bot.id, store: store) }
    }

    private var asleep: some View {
        ScrollView {
            VStack(spacing: 16) {
                switch state?.status {
                case nil, .starting: ProgressView()
                default: Glyph.monitor.image(32).foregroundStyle(Palette.mutedText)
                }
                if state != nil {
                    Text(hint).font(.system(size: 16)).foregroundStyle(Palette.mutedText).multilineTextAlignment(.center)
                }
                if state?.status == .off, let why = state?.error {
                    Text("The computer did not start: \(why)").font(.system(size: 15)).foregroundStyle(Palette.destructive).multilineTextAlignment(.center)
                }
                if state?.status == .off {
                    Button("Wake") { Task { await desk.wake(api, bot: bot.id, store: store) } }
                        .buttonStyle(PrimaryButton())
                        .disabled(desk.pending)
                }
                if state?.status == .running {
                    Button("Open the bot's browser", action: openBrowser).buttonStyle(PrimaryButton())
                }
            }
            .frame(maxWidth: 360)
            .padding(24)
            .frame(maxWidth: .infinity)
        }
        .defaultScrollAnchor(.center)
        .scrollBounceBehavior(.basedOnSize)
    }

    private var hint: LocalizedStringKey {
        switch state?.status {
        case .running: "This computer has no screen: it is made from an image without a desktop."
        case .starting where state?.preparing == true: "The computer is being prepared for its first start. This takes a few minutes, once."
        case .starting: "The computer is starting. Its screen appears in a few seconds."
        default: "The bot's computer is asleep. It wakes by itself when the bot needs it, or you can wake it now."
        }
    }

    private var foot: some View {
        VStack(alignment: .leading, spacing: 10) {
            if let problem = desk.problem { Text(verbatim: problem).font(.system(size: 15)).foregroundStyle(Palette.destructive) }
            if standing == .mine, state?.waiting == true {
                Text("The bot is waiting for you; it goes on where it stopped once you give control back.")
                    .font(.system(size: 14)).foregroundStyle(Palette.mutedText)
            }
            ScreenFoot(words: standing.words, color: standing.color) {
                if mine { ScreenKeyboardButton(open: $typing) }
                if state?.showsScreen == true {
                    if standing == .mine {
                        Button("Give control back") { hold(false) }.buttonStyle(SoftButton()).disabled(desk.pending)
                    } else {
                        Button("Take control") { hold(true) }.buttonStyle(SoftButton()).disabled(desk.pending || desk.link != .live)
                    }
                }
            }
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 10)
    }

    private func hold(_ on: Bool) { Task { await desk.hold(on, api, bot: bot.id, store: store) } }
}

/// The line over a bot's screen that fills the phone's: what it is, and the way out.
struct ScreenHead: View {
    let title: String
    let detail: String?
    let close: () -> Void

    var body: some View {
        HStack(spacing: 10) {
            VStack(alignment: .leading, spacing: 2) {
                Text(verbatim: title).font(.system(size: 16, weight: .semibold)).foregroundStyle(Palette.foreground)
                if let detail, !detail.isEmpty { Text(verbatim: detail).font(.system(size: 13)).foregroundStyle(Palette.mutedText) }
            }
            .lineLimit(1)
            .frame(maxWidth: .infinity, alignment: .leading)
            IconButton(symbol: .x, label: "Close", action: close)
        }
        .padding(.leading, 16)
        .padding(.trailing, 6)
    }
}

/// The line under a bot's screen: who has it, and the buttons that change hands beside those words where both fit, else
/// under them.
struct ScreenFoot<Buttons: View>: View {
    let words: LocalizedStringKey
    let color: Color
    @ViewBuilder let buttons: Buttons

    var body: some View {
        ViewThatFits(in: .horizontal) {
            HStack(spacing: 10) {
                standing.lineLimit(1)
                Spacer(minLength: 0)
                buttons.fixedSize()
            }
            VStack(alignment: .leading, spacing: 8) {
                standing
                HStack(spacing: 10) {
                    Spacer(minLength: 0)
                    buttons
                }
            }
        }
    }

    private var standing: some View {
        HStack(spacing: 10) {
            Circle().fill(color).frame(width: 8, height: 8)
            Text(words).font(.system(size: 15)).foregroundStyle(Palette.mutedText)
        }
    }
}

struct ScreenKeyboardButton: View {
    @Binding var open: Bool

    var body: some View {
        IconButton(symbol: .keyboard, label: open ? "Hide the keyboard" : "Show the keyboard", filled: open) { open.toggle() }
    }
}
