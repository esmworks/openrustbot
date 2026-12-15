import OrbKit
import PhotosUI
import SwiftUI
import UIKit
import UniformTypeIdentifiers

/// A file chosen for the next message, read into memory until it is sent.
struct Picked: Identifiable {
    let id = UUID()
    let name: String
    let mime: String
    let data: Data
}

struct ChatView: View {
    let store: ChatStore
    let api: Api
    let me: Person
    /// Opens another chat, such as a thread, on top of this one; back returns here.
    let openChat: (String) -> Void
    /// Puts another of the bot's chats in this one's place.
    let switchChat: (String) -> Void
    let newChat: (String) -> Void
    let openPanel: (String) -> Void
    /// Opens a routine by its id, from the line a routine's run draws.
    let openRoutine: (String) -> Void
    /// Puts another bot's chat in this one's place.
    var switchBot: (Bot) -> Void = { _ in }
    /// Whether it may: not where back leads to another chat. Asked each time, as the stack under this chat changes.
    var switchesBot: () -> Bool = { false }
    /// A chat between two bots was pushed on top of the one it was opened from; "Close chat" goes back.
    @Environment(\.dismiss) private var dismiss
    @Environment(\.scenePhase) private var scenePhase
    @State private var draft = ""
    /// The message the next one answers.
    @State private var replying: ChatMessage?
    @State private var voice = VoiceNote()
    /// A live voice call with the bot, while one is on.
    @State private var liveCall: LiveCall?
    /// Whether the person chose a live voice, so the chat can call its bot.
    @State private var canCall = false
    @State private var error: String?
    /// Whether the list is read at its end; new words then keep it there.
    @State private var atEnd = true
    @State private var files: [Picked] = []
    @State private var importing = false
    @State private var choosingPhotos = false
    @State private var photos: [PhotosPickerItem] = []
    /// The turns opened to show their tool calls and thinking, kept while this chat is open.
    @State private var opened: Set<String> = []
    /// A person's choice to always see everything, kept on this phone.
    @AppStorage("showWholeTurns") private var showAll = false

    /// How many of the last messages are drawn, and how many more each "Earlier messages" adds.
    static let page = 40
    @State private var shown = Self.page
    @State private var waitedEnough = false
    /// The message a search result opened, lit for a moment after the chat scrolls to it.
    @State private var lit: String?
    /// The message field has the keyboard; the last message is brought up above it.
    @FocusState private var writing: Bool
    /// How far down the screen the bar ends.
    @State private var barBottom: CGFloat = 0

    /// The largest file the server takes.
    static let maxFile = 25 << 20

    var chat: Chat? { store.chats.first { $0.id == store.chat } }
    var bot: Bot? { chat.flatMap { c in store.bots.first { $0.id == c.bot } } }
    /// The two bots of a chat in which one writes to the other, when this chat is one.
    var pair: (from: Bot, to: Bot)? {
        guard let from = chat?.fromBot.flatMap({ id in store.bots.first { $0.id == id } }), let bot else { return nil }
        return (from, bot)
    }
    /// The colour the person's own messages and the send button take: the bot's, as its other apps show it.
    var tintHex: String? { chat?.group == nil ? bot.map { botHex(id: $0.id, color: $0.color, avatar: $0.avatar) } : nil }

    var body: some View {
        VStack(spacing: 0) {
            if loading {
                // The feed brings the saved messages one by one when the app starts; drawn as they came, the chat ran
                // past the person to its end. It shows once they are all here, at its last message.
                ProgressView()
                    .frame(maxWidth: .infinity, maxHeight: .infinity)
                    .task {
                        try? await Task.sleep(for: .seconds(15))
                        waitedEnough = true
                    }
            } else {
                if let pinned = chat?.pinned {
                    pinnedBar(pinned)
                }
                messageList
            }
            threadLines
            if pair != nil {
                closeBar
            } else if let liveCall, !liveCall.over {
                CallBar(call: liveCall)
            } else {
                composer
            }
        }
        .background {
            ZStack(alignment: .top) {
                Palette.background
                // The colour runs well down the chat whether or not anything has been said, so a chat looks the same
                // before and after its first message. Bubbles are opaque and lie over it.
                if let tintHex { BotGlow(hex: tintHex, full: true, barBottom: barBottom) }
            }
            .ignoresSafeArea()
        }
        // Among messages the colour lies over them under the bar. Behind them, a long answer under the bar hid it
        // while the chat slid in, and it showed only once the system's soft edge came on at the end of the slide.
        // It is drawn at half strength: where nothing lies under the bar it adds to the colour behind, and at full
        // strength the band under the bar stood out darker than the rest of the colour.
        .overlay(alignment: .top) {
            if let tintHex, !isEmpty {
                ZStack(alignment: .top) {
                    BarBlur(barBottom: barBottom)
                    BotGlow(hex: tintHex, full: false, barBottom: barBottom).opacity(0.5)
                }
                .ignoresSafeArea()
            }
        }
        // The chat's content starts where the bar ends, which is where the bot's colour fades out.
        .onGeometryChange(for: CGFloat.self) { $0.frame(in: .global).minY } action: { barBottom = $0 }
        .pageBar("")
        // The bot's colour runs on behind the bar instead of stopping under it; the system still softens the messages
        // that scroll beneath it.
        .toolbarBackgroundVisibility(tintHex == nil ? .automatic : .hidden, for: .navigationBar)
        .toolbar {
            ToolbarItem(placement: .principal) {
                if let pair { PairPill(from: pair.from, to: pair.to) } else { pill }
            }
            if let bot, pair == nil {
                if canCall && store.openGroup == nil && liveCall?.over ?? true {
                    ToolbarItem(placement: .topBarTrailing) {
                        Button("Call the bot", glyph: .phone) { startCall() }
                    }
                }
                ToolbarItem(placement: .topBarTrailing) {
                    Button("About the bot", glyph: .panelRight) { openPanel(bot.id) }
                }
            }
        }
    }

    /// The saved messages are still coming after the app started. A feed that never says it has caught up, or one that
    /// cannot connect, does not keep the chat hidden.
    var loading: Bool { !store.caughtUp && store.problem == nil && !waitedEnough }

    /// Nothing has been said in the chat yet, so the bot's colour can fill more of it without being read through.
    var isEmpty: Bool { !loading && store.messages.isEmpty && store.pending.isEmpty && !store.liveOpen }

    var messageList: some View {
        ScrollViewReader { proxy in
            ScrollView {
                // A plain stack, not a lazy one: a lazy list only guesses the height of rows it has not drawn, so
                // a long chat opened at its end landed past its rows and showed nothing until scrolled. The last
                // messages are drawn and measured; earlier ones come a page at a time.
                VStack(alignment: .leading, spacing: 16) {
                    let all = store.messages + store.pending
                    if all.isEmpty && !store.liveOpen {
                        empty
                    }
                    if all.count > shown {
                        Button("Earlier messages", glyph: .arrowUp) { shown += Self.page }
                            .buttonStyle(SoftButton())
                            .frame(maxWidth: .infinity)
                    }
                    // A message that tells of what happened draws a line instead of a bubble, and some draw nothing.
                    let lines = Marks.lines(store.messages)
                    let speakers = Set(all.compactMap { m -> String? in if case .bot(let b) = m.author { b.id } else { nil } }).count
                    ForEach(all.suffix(shown).filter { $0.event == nil || lines.contains($0.id) }, id: \.id) { m in
                        if m.event != nil {
                            let at = store.messages.firstIndex { $0.id == m.id } ?? 0
                            if let words = Marks.words(store.messages, at: at, live: store.liveOpen) {
                                ChatMarkLine(message: m, words: words, store: store, openRoutine: openRoutine, openChat: openChat)
                                    .id(m.id)
                            }
                        } else {
                            let by: String? = if case .bot(let b) = m.author { b.id } else { nil }
                            MessageRow(message: m, me: me.id, group: store.openGroup, tint: tintHex, store: store, api: api, opened: $opened, showAll: showAll,
                                       namesBot: by.map { Marks.namesBot(chat: chat, bot: $0, speakers: speakers) } ?? false,
                                       pinned: chat?.pinned?.id,
                                       reply: { replying = $0; writing = true },
                                       failed: { error = $0 })
                                .id(m.id)
                                .background(lit == m.id ? Palette.brand.opacity(0.16) : .clear, in: RoundedRectangle(cornerRadius: 16))
                                .animation(motion(.easeInOut(duration: 0.3)), value: lit)
                        }
                        if store.resumableTurn != nil, m.id == store.messages.last?.id {
                            Button("Continue") { run { try await api.continueTurn(chat: m.chat) } }
                                .buttonStyle(SoftButton())
                        }
                    }
                    // Drawn by a view of its own, the only one that reads the turn's words: the rows above are not
                    // drawn again for each word that streams in.
                    if store.liveOpen {
                        LiveTurnView(store: store, api: api, opened: $opened, showAll: showAll) {
                            if lit == nil, atEnd { proxy.scrollTo("end", anchor: .bottom) }
                        }
                    }
                    // A card the bot waits on whose turn is older than the messages read, so it is answered here too.
                    UnplacedCards(store: store, api: api, shown: Array(all.suffix(shown)))
                    if let error {
                        Text(error).font(.system(size: 15)).foregroundStyle(Palette.destructive)
                            .frame(maxWidth: .infinity)
                            .multilineTextAlignment(.center)
                    }
                    if let wanted = store.needsNewerApp(Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? "") {
                        Text("This server needs OpenRustBot \(wanted) or newer; update the app to keep using it.")
                            .font(.system(size: 13))
                            .foregroundStyle(Palette.amber)
                            .frame(maxWidth: .infinity)
                            .multilineTextAlignment(.center)
                    }
                    if !store.connected, let problem = store.problem {
                        Text("Connection lost: \(problem)").font(.system(size: 13)).foregroundStyle(Palette.mutedText)
                            .frame(maxWidth: .infinity)
                    }
                    Color.clear.frame(height: 1).id("end")
                }
                .padding(12)
            }
            // Opened at the end; earlier messages shown above keep the person's place.
            .defaultScrollAnchor(.bottom)
            .softTopEdge(drawn: tintHex != nil)
            .scrollDismissesKeyboard(.interactively)
            // The chat always shows its last message when it opens and when the person starts to write.
            .onAppear {
                if store.jumpTo == nil { proxy.scrollTo("end", anchor: .bottom) } else { jump(proxy) }
            }
            .onChange(of: writing) {
                if writing { withMotion { proxy.scrollTo("end", anchor: .bottom) } }
            }
            // Read further up, the person keeps their place as words come; one of their own takes them to the end.
            .onScrollGeometryChange(for: Bool.self) { g in
                g.contentOffset.y + g.containerSize.height >= g.contentSize.height - 120
            } action: { _, now in
                atEnd = now
            }
            .onChange(of: store.messages.count + store.pending.count) { old, new in
                if store.jumpTo != nil {
                    jump(proxy)
                } else if lit == nil, atEnd || (new > old && store.pending.count > 0) {
                    proxy.scrollTo("end", anchor: .bottom)
                }
            }
            .overlay(alignment: .bottomTrailing) {
                if !atEnd {
                    Button {
                        withMotion { proxy.scrollTo("end", anchor: .bottom) }
                    } label: {
                        Glyph.chevronDown.image()
                            .frame(width: 40, height: 40)
                            .background(Palette.background, in: Circle())
                            .overlay(Circle().stroke(Palette.border, lineWidth: 1))
                    }
                    .foregroundStyle(Palette.foreground)
                    .padding(12)
                    .accessibilityLabel(Text("Go to the latest message"))
                }
            }
            .onChange(of: store.jumpTo) { jump(proxy) }
            // A draft belongs to the chat it was written in: kept when another chat takes this one's place, and back
            // when it returns.
            .onChange(of: store.chat) { left, now in
                if let left { store.keepDraft(draft, in: left) }
                // A kept draft does not go into a field that takes a secret, where sending would answer the card.
                draft = now.flatMap { store.asksSecret(in: $0) ? nil : store.takeDraft(of: $0) } ?? ""
            }
            .onAppear {
                if draft.isEmpty, let chat = store.chat, !store.asksSecret(in: chat) { draft = store.takeDraft(of: chat) }
            }
            // The open chat's draft goes into the store as the app leaves the screen, which then keeps it on the phone
            // (`MainView.keep`); a secret being typed for a card never does.
            .onChange(of: scenePhase) {
                // The phone keeps no microphone for an app in the background: the call ends rather than going silent.
                if scenePhase == .background { liveCall?.hangUp() }
                guard let chat = store.chat else { return }
                if scenePhase != .active {
                    store.keepDraft(draft, in: chat)
                } else if !store.asksSecret(in: chat) {
                    // Back on the screen the field holds the draft again; a copy left in the store would come back as
                    // a draft after the message was sent.
                    _ = store.takeDraft(of: chat)
                }
            }
            .onDisappear {
                if let chat = store.chat { store.keepDraft(draft, in: chat) }
                // A note left half recorded is thrown away, and the microphone let go.
                voice.cancel()
                // The call is with this chat's bot: leaving the chat hangs up.
                liveCall?.hangUp()
            }
            .onChange(of: liveCall?.over ?? false) {
                guard let liveCall, liveCall.over else { return }
                if let why = liveCall.endedWords { error = why }
                self.liveCall = nil
            }
            .task(id: store.chat) {
                canCall = !((try? await api.voiceSettings())?.live ?? "").isEmpty
            }
            // A message that never shows up, such as one of a chat that did not open, does not wait for ever.
            .task(id: store.jumpTo) {
                guard let target = store.jumpTo else { return }
                try? await Task.sleep(for: .seconds(5))
                if store.jumpTo == target { store.jumpTo = nil }
            }
        }
    }

    /// Brings the message a search result named into view: enough earlier messages are drawn to include it, the list
    /// scrolls to it and it is lit for a moment. It waits until the chat has the message.
    func jump(_ proxy: ScrollViewProxy) {
        guard let target = store.jumpTo else { return }
        let all = store.messages + store.pending
        guard let at = all.firstIndex(where: { $0.id == target }) else { return }
        store.jumpTo = nil
        shown = max(shown, all.count - at)
        lit = target
        Task {
            // The rows just added to the list need a moment to be measured before it can scroll to one.
            try? await Task.sleep(for: .milliseconds(100))
            withMotion { proxy.scrollTo(target, anchor: .center) }
            try? await Task.sleep(for: .seconds(2))
            if lit == target { lit = nil }
        }
    }

    /// The way back from a chat between two bots, where the person reads but does not write.
    var closeBar: some View {
        Button("Close chat") { dismiss() }
            .buttonStyle(SoftButton())
            .frame(maxWidth: .infinity)
            .padding(.vertical, 16)
    }

    /// Who the chat is with, opening its chats and what can be done with it.
    var pill: some View {
        Menu {
            if let bot {
                Button("New chat", glyph: .squarePen) { newChat(bot.id) }
                    .disabled(bot.archived == true)
                // Every other chat, the latest word first, archived ones after them.
                let listed = listedChats(store, bot: bot.id)
                let others = (listed + store.chats(of: bot.id).filter { $0.archived == true }).filter { $0.id != store.chat }
                if !others.isEmpty {
                    Section("Chats") {
                        ForEach(others, id: \.id) { c in
                            Button { switchChat(c.id) } label: {
                                Text(verbatim: [c.icon, c.title].compactMap { $0 }.joined(separator: " "))
                                if let at = store.latest[c.id]?.createdAt { Text(shortTime(at)) }
                            }
                        }
                    }
                }
                Button("About the bot", glyph: .info) { openPanel(bot.id) }
                // The strip at the right edge, for those who do not pull it out.
                if switchesBot() {
                    let others = railBots(store, keeping: bot.id).filter { $0.id != bot.id }
                    if !others.isEmpty {
                        Section("Switch bot") {
                            ForEach(others, id: \.id) { other in
                                Button { switchBot(other) } label: { Text(verbatim: other.name) }
                            }
                        }
                    }
                }
            }
            Toggle(isOn: $showAll) { Label("Show everything", glyph: .scrollText) }
        } label: {
            HStack(spacing: 8) {
                if let bot {
                    BotAvatar(id: bot.id, name: bot.name, avatar: bot.avatar, color: bot.color, size: 28)
                } else {
                    Glyph.users.image(16).frame(width: 28, height: 28)
                        .background(Palette.muted, in: Circle())
                }
                Text(bot?.name ?? chat?.title ?? "")
                    .font(.system(size: 17, weight: .semibold))
                    .foregroundStyle(Palette.foreground)
                    .lineLimit(1)
                Glyph.chevronDown.image(16).foregroundStyle(Palette.mutedText)
            }
            .padding(.leading, 6)
            .padding(.trailing, 12)
            .frame(maxWidth: 230)
            .frame(height: 40)
            .background(Palette.background, in: Capsule())
            .overlay(Capsule().stroke(Palette.border, lineWidth: 1))
        }
        .accessibilityLabel(Text(bot?.name ?? chat?.title ?? ""))
    }

    /// A chat with nothing in it yet: who it is with, toward the top so the keyboard leaves it in view.
    var empty: some View {
        VStack(spacing: 12) {
            if let bot {
                BotAvatar(id: bot.id, name: bot.name, avatar: bot.avatar, color: bot.color, size: 72)
                Text(bot.name).font(.system(size: 22, weight: .semibold)).foregroundStyle(Palette.foreground)
                if let about = bot.description, !about.isEmpty {
                    Text(about).font(.system(size: 16)).foregroundStyle(Palette.mutedText).multilineTextAlignment(.center)
                }
            } else if let chat {
                Text(chat.title).font(.system(size: 22, weight: .semibold)).foregroundStyle(Palette.foreground)
            }
        }
        .frame(maxWidth: .infinity)
        .padding(.horizontal, 24)
        .padding(.top, 80)
    }

    /// How a thread stands, in words: a failed or stopped one is not shown as done.
    func threadState(_ t: Chat) -> String {
        if t.runningTurn != nil { return String(localized: "running") }
        switch t.threadStatus {
        case .failed: return String(localized: "failed")
        case .stopped: return String(localized: "stopped")
        default: return String(localized: "done")
        }
    }

    /// A line for each thread the bot opened from this chat: how it stands, a tap opens it, a running one can be stopped.
    @ViewBuilder var threadLines: some View {
        if let chat = store.chat {
            let threads = Array(store.threads(of: chat).prefix(4))
            if !threads.isEmpty {
                VStack(spacing: 6) {
                    ForEach(threads, id: \.id) { t in
                        HStack(spacing: 8) {
                            Button { openChat(t.id) } label: {
                                Label("Thread: \(t.title) — \(threadState(t))", glyph: .gitBranch, size: 18)
                                    .font(.system(size: 15))
                                    .foregroundStyle(Palette.foreground)
                                    .lineLimit(1)
                                    .frame(maxWidth: .infinity, alignment: .leading)
                            }
                            if t.runningTurn != nil {
                                Button("Stop", glyph: .square) { run { try await api.stop(chat: t.id) } }
                                    .labelStyle(.iconOnly)
                                    .foregroundStyle(Palette.foreground)
                            }
                        }
                        .padding(.horizontal, 12)
                        .frame(minHeight: 40)
                        .background(Palette.muted, in: RoundedRectangle(cornerRadius: 12))
                    }
                }
                .padding(.horizontal, 12)
                .padding(.bottom, 6)
            }
        }
    }

    /// A card asking one secret question takes the message field's place: what is written goes to the card only.
    var secretQuestion: (card: String, question: String)? {
        guard let card = store.waitingCard, case .question(let q) = card.spec, q.questions.count == 1,
              q.questions[0].secret == true else { return nil }
        return (card.id, q.questions[0].id)
    }

    /// The word being written, when it starts with `@`: its text after the sign.
    var mentionQuery: String? {
        guard store.openGroup != nil, secretQuestion == nil, let word = draft.split(separator: " ", omittingEmptySubsequences: false).last,
              word.hasPrefix("@"), !draft.hasSuffix("\n") else { return nil }
        return String(word.dropFirst())
    }

    /// The group's bots the word being written could mean.
    var mentions: [GroupBot] {
        guard let query = mentionQuery, let group = store.openGroup else { return [] }
        return group.bots.filter { query.isEmpty || $0.name.lowercased().hasPrefix(query.lowercased()) }
    }

    func mention(_ bot: GroupBot) {
        guard mentionQuery != nil, let at = draft.lastIndex(of: "@") else { return }
        draft = String(draft[..<at]) + "@\(bot.name) "
    }

    /// The message pinned over the chat: a press shows it, and it can be unpinned here.
    func pinnedBar(_ pinned: Quoted) -> some View {
        HStack(spacing: 10) {
            Glyph.pin.image(16).foregroundStyle(Palette.mutedText)
            Button { store.jumpTo = pinned.id } label: {
                Text(verbatim: pinned.text).font(.system(size: 15)).foregroundStyle(Palette.foreground).lineLimit(1)
                    .frame(maxWidth: .infinity, alignment: .leading)
            }
            Button("Unpin", glyph: .x) {
                if let chat = store.chat { run { try await api.pin(chat: chat, message: nil) } }
            }
            .labelStyle(.iconOnly)
            .foregroundStyle(Palette.mutedText)
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 8)
        .background(Palette.card)
    }

    var composer: some View {
        VStack(alignment: .leading, spacing: 0) {
            if let replying {
                HStack(spacing: 8) {
                    Quote(text: plain(replying.parts))
                    Spacer(minLength: 0)
                    Button("Cancel", glyph: .x) { self.replying = nil }
                        .labelStyle(.iconOnly)
                        .foregroundStyle(Palette.mutedText)
                        .frame(width: 28, height: 28)
                }
                .padding(.horizontal, 8)
                .padding(.top, 6)
            }
            if !mentions.isEmpty {
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(spacing: 8) {
                        ForEach(mentions, id: \.id) { bot in
                            Button { mention(bot) } label: {
                                HStack(spacing: 6) {
                                    BotAvatar(id: bot.id, name: bot.name, avatar: bot.avatar, color: bot.color, size: 22)
                                    Text(verbatim: bot.name).font(.system(size: 16)).foregroundStyle(Palette.foreground)
                                }
                                .padding(.leading, 5)
                                .padding(.trailing, 10)
                                .frame(height: 32)
                                .background(Palette.muted, in: Capsule())
                            }
                        }
                    }
                    .padding(.horizontal, 8)
                    .padding(.top, 6)
                }
            }
            if !files.isEmpty {
                ScrollView(.horizontal, showsIndicators: false) {
                    HStack(spacing: 8) {
                        ForEach(files) { f in
                            HStack(spacing: 8) {
                                (f.mime.hasPrefix("image/") ? Glyph.image : .file).image()
                                    .frame(width: 32, height: 32)
                                    .background(Palette.muted, in: RoundedRectangle(cornerRadius: 9))
                                Text(f.name).font(.system(size: 16)).lineLimit(1)
                                Button("Remove", glyph: .x) { files.removeAll { $0.id == f.id } }
                                    .labelStyle(.iconOnly)
                                    .font(.system(size: 13, weight: .semibold))
                                    .foregroundStyle(Palette.mutedText)
                                    .frame(width: 22, height: 22)
                            }
                            .foregroundStyle(Palette.foreground)
                            .padding(5)
                            .padding(.trailing, 1)
                            .frame(maxWidth: 220)
                            .overlay(RoundedRectangle(cornerRadius: 14).stroke(Palette.border, lineWidth: 1))
                        }
                    }
                    .padding(.horizontal, 8)
                    .padding(.top, 6)
                    .padding(.bottom, 2)
                }
            }
            field
        }
        .padding(4)
        .background(Palette.card, in: RoundedRectangle(cornerRadius: 24))
        .overlay(RoundedRectangle(cornerRadius: 24).stroke(Palette.border, lineWidth: 1))
        .shadow(color: .black.opacity(0.05), radius: 2, y: 1)
        .padding(.horizontal, 12)
        .padding(.top, 4)
        .padding(.bottom, 8)
        .fileImporter(isPresented: $importing, allowedContentTypes: [.item], allowsMultipleSelection: true) { result in
            switch result {
            case .success(let urls): urls.forEach(attach)
            case .failure(let e): error = String(localized: "Could not choose the file: \(e.localizedDescription)")
            }
        }
        .photosPicker(isPresented: $choosingPhotos, selection: $photos, matching: .images)
        // The field starts empty either way: a draft is not sent as the secret, and an unsent secret does not show.
        .onChange(of: secretQuestion?.card) { draft = "" }
        .onChange(of: photos) {
            let chosen = photos
            photos = []
            for item in chosen { Task { await attach(item) } }
        }
    }

    var canSend: Bool {
        !draft.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty || (!files.isEmpty && secretQuestion == nil)
    }

    var field: some View {
        HStack(alignment: .bottom, spacing: 0) {
            // The server takes no files in a group chat, where a bot's tools are not the owner's.
            if store.openGroup == nil {
                Menu {
                    Button("File", glyph: .file) { importing = true }
                    // A picker inside a menu does not open; the menu's button opens it from the composer.
                    Button("Photo", glyph: .image) { choosingPhotos = true }
                } label: {
                    Glyph.plus.image(24)
                        .foregroundStyle(Palette.mutedText)
                        .frame(width: 36, height: 36)
                }
                .accessibilityLabel(Text("Attach"))
                .disabled(secretQuestion != nil)
            }
            Group {
                if voice.recording, let started = voice.started {
                    RecordingStrip(started: started, stopped: voice.stopped) { voice.cancel() }
                } else if secretQuestion != nil {
                    SecureField("Secret answer", text: $draft)
                } else {
                    let prompt: LocalizedStringKey = store.openGroup == nil ? "Message" : "Message · choose a bot with @"
                    TextField(prompt, text: $draft, axis: .vertical)
                        .lineLimit(1...6)
                }
            }
            .focused($writing)
            .font(.system(size: 17))
            .foregroundStyle(Palette.foreground)
            .padding(.horizontal, store.openGroup == nil ? 8 : 12)
            .padding(.vertical, 7)
            if voice.recording {
                Button { sendVoice() } label: {
                    Glyph.arrowUp.image(22)
                        .foregroundStyle(tintHex == nil ? Palette.onPrimary : .white)
                        .frame(width: 36, height: 36)
                        .background(tintHex.map { Color(hex: $0) } ?? Palette.primary, in: Circle())
                }
                .accessibilityLabel(Text("Send the voice note"))
            } else if store.liveOpen && !canSend {
                Button {
                    if let chat = store.chat { run { try await api.stop(chat: chat) } }
                } label: {
                    RoundedRectangle(cornerRadius: 2).fill(Palette.foreground).frame(width: 12, height: 12)
                        .frame(width: 36, height: 36)
                        .background(Palette.muted, in: Circle())
                }
                .accessibilityLabel(Text("Stop"))
            } else if !canSend && secretQuestion == nil && store.openGroup == nil {
                // Nothing written: the button records a voice note, which the bot reads as the words said.
                Button {
                    Task { if let why = await voice.start(wanted: { !canSend }) { error = why } }
                } label: {
                    Glyph.mic.image(22)
                        .foregroundStyle(Palette.foreground)
                        .frame(width: 36, height: 36)
                        .background(Palette.muted, in: Circle())
                }
                .accessibilityLabel(Text("Record a voice note"))
            } else {
                Button { send() } label: {
                    Glyph.arrowUp.image(22)
                        .foregroundStyle(tintHex == nil ? Palette.onPrimary : .white)
                        .frame(width: 36, height: 36)
                        .background(tintHex.map { Color(hex: $0) } ?? Palette.primary, in: Circle())
                        .opacity(canSend ? 1 : 0.5)
                }
                .accessibilityLabel(Text("Send"))
                .disabled(!canSend)
            }
        }
    }

    /// Reads a file the person chose; one over the server's limit is named instead.
    func attach(_ url: URL) {
        let scoped = url.startAccessingSecurityScopedResource()
        defer { if scoped { url.stopAccessingSecurityScopedResource() } }
        let size = (try? url.resourceValues(forKeys: [.fileSizeKey]).fileSize) ?? 0
        guard size <= Self.maxFile else {
            error = String(localized: "\(url.lastPathComponent) is larger than 25 MB.")
            return
        }
        do {
            let data = try Data(contentsOf: url)
            let mime = UTType(filenameExtension: url.pathExtension)?.preferredMIMEType ?? "application/octet-stream"
            files.append(Picked(name: url.lastPathComponent, mime: mime, data: data))
        } catch {
            self.error = String(localized: "\(url.lastPathComponent) could not be read: \(error.localizedDescription)")
        }
    }

    func attach(_ item: PhotosPickerItem) async {
        let type = item.supportedContentTypes.first { $0.preferredMIMEType != nil } ?? .jpeg
        guard let data = try? await item.loadTransferable(type: Data.self) else {
            error = String(localized: "The photo could not be read.")
            return
        }
        guard data.count <= Self.maxFile else {
            error = String(localized: "The photo is larger than 25 MB.")
            return
        }
        let name = "foto-\(files.count + 1).\(type.preferredFilenameExtension ?? "jpg")"
        files.append(Picked(name: name, mime: type.preferredMIMEType ?? "image/jpeg", data: data))
    }

    /// Calls the chat's bot; a voice note being recorded is dropped, as the call takes the microphone.
    func startCall() {
        guard liveCall?.over ?? true, let chat = store.chat else { return }
        voice.cancel()
        writing = false
        let call = LiveCall(chat: chat)
        liveCall = call
        Task {
            if let why = await call.start(api: api) {
                error = why
                if liveCall === call { liveCall = nil }
            }
        }
    }

    func send() {
        let text = draft.trimmingCharacters(in: .whitespacesAndNewlines)
        guard let chat = store.chat else { return }
        // A secret goes to its card only; files wait for the next message.
        if let secret = secretQuestion {
            guard !text.isEmpty else { return }
            draft = ""
            Task {
                do {
                    _ = try await api.answerCard(secret.card, values: [CardValue(id: secret.question, values: [text])])
                    error = nil
                } catch {
                    // The answer comes back to be sent again while its card still asks it; a card closed meanwhile
                    // would leave the secret in the plain message field, one tap from the chat.
                    if store.chat == chat && draft.isEmpty && secretQuestion?.card == secret.card { draft = text }
                    self.error = error.localizedDescription
                }
            }
            return
        }
        guard !text.isEmpty || !files.isEmpty else { return }
        let sending = files
        let answering = replying?.id
        draft = ""
        files = []
        replying = nil
        var parts: [Part] = text.isEmpty ? [] : [.text(PartText(text: text))]
        parts += sending.map { .file(PartFile(id: "", name: $0.name, mime: $0.mime, size: UInt64($0.data.count))) }
        let nonce = UUID().uuidString
        store.addPending(ChatMessage(id: "pending-\(nonce)", chat: chat, author: .person(AuthorPerson(id: me.id, name: me.name)),
                                     parts: parts, createdAt: Int64(Date().timeIntervalSince1970 * 1000),
                                     turn: nil, clientNonce: nonce, status: .done))
        Task {
            do {
                // Each file goes up first; the message then names them.
                var ids: [String] = []
                for f in sending {
                    ids.append(try await api.upload(name: f.name, mime: f.mime, data: f.data).id)
                }
                _ = try await api.send(chat: chat, nonce: nonce, text: text, files: ids, replyTo: answering)
                error = nil
                let open = store.chats.first { $0.id == chat }
                let bot = open.flatMap { c in store.bots.first { $0.id == c.bot } }
                // A group has no single bot to name; its title says whose turn it is.
                TurnActivity.start(chat: chat, bot: open?.group != nil ? open?.title ?? String(localized: "Group") : bot?.name ?? String(localized: "Bot"), api: api)
            } catch {
                store.dropPending(nonce: nonce)
                // What was written comes back to be sent again: into the field, after anything written since, or into
                // the draft of the chat it was written in when the person has moved to another.
                if store.chat == chat {
                    let now = draft.trimmingCharacters(in: .whitespacesAndNewlines)
                    if !text.isEmpty { draft = now.isEmpty ? text : text + "\n\n" + draft }
                    files = sending + files
                } else if !text.isEmpty {
                    store.addToDraft(text, in: chat)
                }
                self.error = String(localized: "Could not send the message: \(error.localizedDescription)")
            }
        }
    }

    /// Sends the voice note being recorded, as the message's one file.
    func sendVoice() {
        switch voice.finish() {
        case .note(let name, let data):
            files.append(Picked(name: name, mime: "audio/mp4", data: data))
            send()
        case .silent:
            error = String(localized: "Nothing was heard in the voice note, so it was not sent.")
        case .tooShort:
            break
        }
    }

    func run(_ work: @escaping @Sendable () async throws -> Void) {
        Task {
            do {
                try await work()
                error = nil
            } catch {
                self.error = error.localizedDescription
            }
        }
    }
}

/// A small button on a muted round ground, inside a chat.
struct SoftButton: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .font(.system(size: 16, weight: .medium))
            .foregroundStyle(Palette.foreground)
            .padding(.horizontal, 14)
            .frame(height: 34)
            .background(configuration.isPressed ? Palette.accent : Palette.muted, in: Capsule())
    }
}

/// The turn being written in the open chat. It alone reads the turn's words, so only it is drawn again as they stream
/// in; `grew` follows each change, to keep the chat at its end.
struct LiveTurnView: View {
    let store: ChatStore
    let api: Api
    @Binding var opened: Set<String>
    let showAll: Bool
    let grew: () -> Void

    var body: some View {
        if let live = store.live {
            PartsView(turn: live.turn, parts: live.parts, writing: true, store: store, api: api, opened: $opened, showAll: showAll)
                .onChange(of: live) { grew() }
        }
    }
}

/// The open chat's waiting cards that no message shown holds. A view of its own, as which cards the running turn
/// holds changes with its words, and the rows around it are not drawn again for each.
struct UnplacedCards: View {
    let store: ChatStore
    let api: Api
    let shown: [ChatMessage]

    var body: some View {
        ForEach(store.unplacedCards(shown: shown), id: \.id) { card in
            CardView(card: card, api: api, store: store)
        }
    }
}
