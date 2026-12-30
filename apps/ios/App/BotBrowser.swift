import OrbKit
import SwiftUI
import UIKit

/// The bot's browser as the person watches it: its page, its tabs, what the bot does there and who holds it.
@MainActor @Observable final class BrowserWatch {
    private(set) var link = ComputerDesk.Link.connecting
    private(set) var picture: UIImage?
    private(set) var view: BrowserView?
    /// The bot browses on its computer's desktop: it is seen there.
    private(set) var onComputer = false
    var problem: String?
    @ObservationIgnored private var line: BrowserLine?

    init(first: UIImage?) { picture = first }

    var held: Bool { view?.held == true }

    /// Watches until the task is cancelled or the browser closes.
    func watch(_ api: Api, bot: String) async {
        link = .connecting
        do {
            let line = try await api.watchBrowser(bot: bot)
            self.line = line
            defer {
                line.close()
                self.line = nil
            }
            await withTaskCancellationHandler {
                do {
                    try await read(line)
                } catch {
                    if line.onComputer { onComputer = true }
                }
            } onCancel: {
                line.close()
            }
        } catch {
            problem = error.localizedDescription
        }
        guard !Task.isCancelled else { return }
        view = nil
        link = .lost
    }

    private func read(_ line: BrowserLine) async throws {
        var watching = false
        while !Task.isCancelled {
            switch try await line.receive() {
            case .picture(let jpeg):
                // A server that says nothing first does not know watching: it would speak of a screen this page cannot read.
                guard watching else { return }
                if let shown = await UIImage(data: jpeg)?.byPreparingForDisplay() { picture = shown }
                link = .live
                line.askNext()
            case .said(.watching): watching = true
            case .said(.view(let now)):
                view = now
                // A browser with no page yet sends no picture; its tabs and address are of use all the same.
                if picture != nil { link = .live }
            case .said(.failed(let f)): problem = f.error
            case .said(.closed):
                problem = String(localized: "The bot's browser closed.")
                return
            case .said(.unknown): break
            }
        }
    }

    func send(_ input: Data) { line?.send(input) }

    func ask(_ ask: BrowserAsk) {
        problem = nil
        line?.ask(ask)
    }
}

/// The page the bot is on, filling the screen as the bot works on it. The person takes the browser over when the page
/// needs them; its page, keys, address and tabs are theirs then, and the bot's steps in it wait until it is given back.
struct BrowserPage: View {
    let store: ChatStore
    let api: Api
    let bot: Bot
    /// Sends words to the bot in its chat, which is the open one; none where no chat is open.
    let send: ((String) -> Void)?
    /// Opens the bot's computer in this page's place, for a bot that browses on its desktop.
    var openComputer: (() -> Void)?
    @Environment(\.dismiss) private var dismiss
    @Environment(\.scenePhase) private var scenePhase
    @State private var watch: BrowserWatch
    @State private var tries = 0
    @State private var typing = false
    @State private var control = false
    @State private var address = ""
    @State private var note = ""
    /// The next tap marks a part of the page for the bot.
    @State private var pointing = false
    /// The chat's last message as the page was opened, or the reply the person closed: one after it is shown here.
    @State private var readUpTo: String?
    @State private var ask: Ask?
    @FocusState private var field: Field?

    private enum Field { case address, note }
    private struct Watch: Equatable { let on: Bool, tries: Int }

    init(store: ChatStore, api: Api, bot: Bot, first: UIImage?, send: ((String) -> Void)?, openComputer: (() -> Void)? = nil) {
        (self.store, self.api, self.bot, self.send, self.openComputer) = (store, api, bot, send, openComputer)
        _watch = State(initialValue: BrowserWatch(first: first))
        _readUpTo = State(initialValue: store.messages.last?.id)
    }

    private var held: Bool { watch.held && watch.link == .live }
    private var view: BrowserView? { watch.view }

    var body: some View {
        VStack(spacing: 0) {
            ScreenHead(title: pageName(view?.tab) ?? String(localized: "Browser"), detail: bot.name) { dismiss() }
            if view != nil { bar }
            Group {
                if watch.onComputer {
                    onComputer
                } else if watch.link != .lost, let picture = watch.picture {
                    RemoteScreen(picture: picture, marked: marked, send: held ? { watch.send($0) } : nil,
                                 point: pointing ? { point($0, $1) } : nil)
                        .accessibilityLabel(Text(verbatim: pageName(view?.tab) ?? String(localized: "Browser")))
                } else {
                    ScreenWaiting(lost: watch.link == .lost) { tries += 1 }
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity)
            .background(Palette.muted)
            .overlay { if held { Rectangle().stroke(.orange, lineWidth: 2).allowsHitTesting(false) } }
            .overlay(alignment: .bottom) { if let reply { replyCard(reply) } }
            if held, typing { ScreenKeyBar(send: watch.send, control: $control) }
            foot
        }
        .background {
            ScreenKeys(open: $typing) { words in
                watch.send(RfbInput.type(words, control: control))
                control = false
            } delete: {
                watch.send(RfbInput.press(.backspace, control: control))
                control = false
            }
            .frame(width: 1, height: 1)
            .accessibilityHidden(true)
        }
        .background { Palette.background.ignoresSafeArea() }
        .asks($ask) { watch.problem = $0 }
        // Not kept open while the app is away: the browser goes back to the bot then.
        .task(id: Watch(on: scenePhase != .background, tries: tries)) {
            if scenePhase != .background { await watch.watch(api, bot: bot.id) }
        }
        .onChange(of: view?.address) { _, now in if field != .address { address = now ?? "" } }
        .onChange(of: field) { _, now in
            if now == nil { address = view?.address ?? "" }
            if now != nil { typing = false }
            // An address is written anew far more often than it is mended, so the first key takes the old one's place.
            if now == .address {
                DispatchQueue.main.async { UIApplication.shared.sendAction(#selector(UIResponder.selectAll(_:)), to: nil, from: nil, for: nil) }
            }
        }
        .onChange(of: held) { _, now in if !now { (typing, control) = (false, false) } }
    }

    private var onComputer: some View {
        VStack(spacing: 16) {
            Text("The bot browses on its computer, so its pages are seen there.")
                .font(.system(size: 16)).foregroundStyle(Palette.mutedText).multilineTextAlignment(.center)
            if let openComputer { Button("Open the bot's computer", action: openComputer).buttonStyle(SoftButton()) }
        }
        .padding(24)
    }

    // The address and the tabs.

    private var bar: some View {
        HStack(spacing: 2) {
            tool(.chevronLeft, "Back", view?.back == true, .back(BrowserAskBack()))
            tool(.chevronRight, "Forward", view?.forward == true, .forward(BrowserAskForward()))
            TextField("Address or search", text: $address)
                .font(.system(size: 15))
                .foregroundStyle(held ? Palette.foreground : Palette.mutedText)
                .textInputAutocapitalization(.never)
                .autocorrectionDisabled()
                .keyboardType(.webSearch)
                .submitLabel(.go)
                .focused($field, equals: .address)
                .disabled(!held)
                .onSubmit {
                    let asked = address.trimmingCharacters(in: .whitespacesAndNewlines)
                    if !asked.isEmpty { watch.ask(.open(BrowserAskOpen(address: asked))) }
                }
                .padding(.horizontal, 12)
                .frame(height: 36)
                .background(Palette.muted, in: RoundedRectangle(cornerRadius: 10))
            tool(.rotateCw, "Reload", true, .reload(BrowserAskReload()))
            more
        }
        .padding(.horizontal, 6)
        .padding(.bottom, 6)
        .environment(\.layoutDirection, .leftToRight)
    }

    private func tool(_ glyph: Glyph, _ name: LocalizedStringKey, _ on: Bool, _ ask: BrowserAsk) -> some View {
        IconButton(symbol: glyph, label: name) { watch.ask(ask) }
            .disabled(!held || !on)
            .opacity(held && on ? 1 : 0.35)
    }

    private var more: some View {
        SwiftUI.Menu {
            if let view {
                Picker("Tabs", selection: Binding { view.shown } set: { watch.ask(.select(BrowserAskSelect(tab: $0))) }) {
                    ForEach(view.tabs, id: \.id) { tab in
                        Text(verbatim: pageName(tab) ?? String(localized: "New tab")).tag(tab.id)
                    }
                }
                .disabled(!held)
                Button("New tab", glyph: .plus) { watch.ask(.newTab(BrowserAskNewTab())) }.disabled(!held)
                Button("Close tab", glyph: .x) { watch.ask(.close(BrowserAskClose(tab: view.shown))) }.disabled(!held || view.tabs.count < 2)
                if view.points == true, send != nil {
                    Button(pointing ? "Stop pointing" : "Point at a part of the page", glyph: .mousePointer) { pointing.toggle() }
                }
                if view.forgets == true {
                    Button("Forget this site", glyph: .eraser, role: .destructive, action: forget).disabled(!held || view.site == nil)
                }
            }
        } label: {
            Glyph.ellipsis.image(22).foregroundStyle(Palette.foreground).frame(width: 44, height: 44).contentShape(Rectangle())
        }
        .accessibilityLabel(Text("More"))
    }

    private func forget() {
        guard let site = view?.site else { return }
        let watch = watch
        ask = Ask(title: String(localized: "Forget \(site.name)?"),
                  words: String(localized: "What \(site.name) keeps in this browser is deleted, its sign-in included. Your other bots that share this browser profile are signed out of it too. Other sites are left as they are."),
                  yes: String(localized: "Forget")) {
            watch.ask(.forget(BrowserAskForget(address: site.address)))
        }
    }

    // Pointing at a part of the page, which the next words are about.

    private var marked: CGRect? {
        guard let place = view?.pointed?.place, place.count == 4 else { return nil }
        return CGRect(x: place[0], y: place[1], width: place[2], height: place[3])
    }

    private func point(_ x: Int, _ y: Int) {
        watch.ask(.point(BrowserAskPoint(x: Double(x), y: Double(y))))
        pointing = false
        field = .note
    }

    // Who holds it, and the words to the bot.

    private var standing: (words: LocalizedStringKey, color: Color) {
        if pointing { return ("Tap the part of the page your message is about.", .blue) }
        guard let view else { return ("Connecting to the screen…", Palette.mutedText) }
        if view.held { return ("You are using the bot's browser; the bot waits until you are done.", .orange) }
        if view.waiting { return ("The bot finishes its step first…", Palette.mutedText) }
        if let doing = view.doing { return (BrowserGlance.words(doing), Palette.success) }
        if send != nil, store.liveOpen { return ("The bot is working…", Palette.success) }
        return ("The bot is not using the browser now", Palette.mutedText)
    }

    private var foot: some View {
        VStack(alignment: .leading, spacing: 10) {
            if let problem = watch.problem, !watch.onComputer {
                Text(verbatim: problem).font(.system(size: 15)).foregroundStyle(Palette.destructive)
            }
            ScreenFoot(words: standing.words, color: standing.color) {
                if held { ScreenKeyboardButton(open: $typing) }
                if let view {
                    if view.held {
                        Button("Give back to the bot") { watch.ask(.release(BrowserAskRelease())) }.buttonStyle(SoftButton())
                    } else {
                        Button("Take over") { watch.ask(.take(BrowserAskTake())) }.buttonStyle(SoftButton()).disabled(view.waiting)
                    }
                }
            }
            if send != nil, view != nil, !typing { noteField }
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 10)
    }

    private var noteField: some View {
        HStack(spacing: 8) {
            if let part = view?.pointed {
                Button { watch.ask(.unpoint(BrowserAskUnpoint())) } label: {
                    HStack(spacing: 4) {
                        Text(verbatim: partName(part)).lineLimit(1)
                        Glyph.x.image(12)
                    }
                    .font(.system(size: 14))
                    .foregroundStyle(Palette.foreground)
                    .padding(.horizontal, 10)
                    .frame(maxWidth: 160, minHeight: 28)
                    .fixedSize(horizontal: true, vertical: false)
                    .background(Color.blue.opacity(0.2), in: RoundedRectangle(cornerRadius: 8))
                }
                .buttonStyle(.plain)
                .accessibilityHint(Text("Not about this part"))
            }
            TextField("Write to the bot", text: $note)
                .font(.system(size: 16))
                .foregroundStyle(Palette.foreground)
                .submitLabel(.send)
                .focused($field, equals: .note)
                .onSubmit(sendNote)
        }
        .padding(.horizontal, 14)
        .frame(minHeight: 44)
        .background(Palette.muted, in: RoundedRectangle(cornerRadius: 12))
    }

    private func partName(_ part: PagePart) -> String {
        let words = part.label.trimmingCharacters(in: .whitespacesAndNewlines)
        if words.isEmpty { return String(localized: "The marked part") }
        return words.count > 24 ? words.prefix(24) + "…" : words
    }

    /// The bot needs its browser to do what it is told, so it is given back first. A card the bot waits on is answered
    /// in the chat, where it is seen: the words go to the chat's field, and the chat is shown.
    private func sendNote() {
        let words = note.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !words.isEmpty, let send else { return }
        if view?.held == true || view?.waiting == true { watch.ask(.release(BrowserAskRelease())) }
        note = ""
        send(words)
        if store.waitingCard != nil { dismiss() }
    }

    // The bot's answer to them.

    private var reply: ChatMessage? {
        guard send != nil, !store.liveOpen, let last = store.messages.last, last.id != readUpTo, case .bot = last.author, !words(last).isEmpty else { return nil }
        return last
    }

    private func words(_ m: ChatMessage) -> String {
        m.parts.compactMap { if case .text(let t) = $0 { t.text.trimmingCharacters(in: .whitespacesAndNewlines) } else { nil } }
            .filter { !$0.isEmpty }.joined(separator: "\n\n").replacingOccurrences(of: "**", with: "")
    }

    private func replyCard(_ m: ChatMessage) -> some View {
        VStack(alignment: .leading, spacing: 8) {
            Text(verbatim: words(m)).font(.system(size: 16)).foregroundStyle(Palette.foreground).lineLimit(8)
            HStack(spacing: 8) {
                Button("Open in chat") { dismiss() }.buttonStyle(SoftButton())
                Button("Close") { readUpTo = m.id }.buttonStyle(SoftButton())
            }
        }
        .frame(maxWidth: 560, alignment: .leading)
        .padding(14)
        .background(Palette.card, in: RoundedRectangle(cornerRadius: 14))
        .overlay(RoundedRectangle(cornerRadius: 14).stroke(Palette.border, lineWidth: 1))
        .padding(12)
    }
}
