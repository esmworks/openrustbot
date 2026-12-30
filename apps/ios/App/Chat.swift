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

/// Where the chat's list is held until the person scrolls it.
enum ListHold {
    /// At its end, as new words come.
    case end
    /// At its first new message, while messages under it still come and are measured.
    case new
    /// Where the person left it.
    case none
}

struct ChatView: View {
    let store: ChatStore
    let api: Api
    let me: Person
    /// Who is on the server, to name those who read a shared chat.
    var people: [PersonInfo] = []
    /// Opens another chat, such as a thread, on top of this one; back returns here.
    let openChat: (String) -> Void
    /// Puts another of the bot's chats in this one's place.
    let switchChat: (String) -> Void
    let newChat: (String) -> Void
    let openPanel: (String) -> Void
    /// Opens a routine by its id, from the line a routine's run draws.
    let openRoutine: (String) -> Void
    /// Opens another page, such as the bot's editor, over this chat.
    let open: (MainView.Route) -> Void
    /// Puts another bot's chat in this one's place.
    var switchBot: (Bot) -> Void = { _ in }
    /// Whether it may: not where back leads to another chat. Asked each time, as the stack under this chat changes.
    var switchesBot: () -> Bool = { false }
    /// A chat between two bots was pushed on top of the one it was opened from; "Close chat" goes back.
    @Environment(\.dismiss) private var dismiss
    @Environment(\.scenePhase) private var scenePhase
    @State var draft = ""
    @State var typingTold = TypingTold()
    /// The last draft put back into the field, which no one typed.
    @State var draftPutBack: String?
    /// The message the next one answers.
    @State var replying: ChatMessage?
    @State var voice = VoiceNote()
    /// The server is writing out what was dictated.
    @State var writingOut = false
    /// A live voice call with the bot, while one is on.
    @State private var liveCall: LiveCall?
    /// Whether the person chose a live voice, so the chat can call its bot.
    @State private var canCall = false
    /// Whether they chose a model that writes out what is said.
    @State private var canDictate = false
    @State var error: String?
    /// What an action in the chat did, shown until the next one.
    @State var said: String?
    @State var asking: ChatAsk?
    @State var sheet: ChatSheet?
    @State var reader = ReadAloud()
    /// The message the person is likely to send next, and the reply it was last asked for.
    @State var next: Suggested?
    @State var nextAsked: String?
    @AppStorage(ChatView.suggestsKey) var suggestsNext = false
    /// The bot's skills, read once `/` or `$` is typed.
    @State var skills: [Skill] = []
    /// Whether the list is read at its end; new words then keep it there.
    @State private var atEnd = true
    /// The list is held at its end or its first new message until the person scrolls: set when the chat opens and when
    /// they ask for the latest message. The chat's messages often come a moment after it opens, so one scroll to the end
    /// left it at the top.
    @State private var hold = ListHold.end
    /// Where the list is; moved to its bottom edge rather than to a row.
    @State private var position = ScrollPosition(edge: .bottom)
    @State var files: [Picked] = []
    @State private var importing = false
    @State private var choosingPhotos = false
    @State private var photos: [PhotosPickerItem] = []
    /// The turns opened to show their tool calls and thinking, kept while this chat is open.
    @State private var opened: Set<String> = []
    /// A person's choice to always see everything, kept on this phone.
    @AppStorage("showWholeTurns") var showAll = false

    /// How many of the last messages are drawn, and how many more each "Earlier messages" adds.
    static let page = 40
    @State private var shown = Self.page
    @State private var waitedEnough = false
    /// The message a search result opened, lit for a moment after the chat scrolls to it.
    @State private var lit: String?
    /// The message field has the keyboard; the last message is brought up above it.
    @FocusState var writing: Bool

    /// The largest file the server takes.
    static let maxFile = 25 << 20

    var chat: Chat? { store.chats.first { $0.id == store.chat } }
    /// The bot the chat is with. A group has none: it is kept under its first bot, which is only one of those answering.
    var bot: Bot? { chat.flatMap { c in c.group == nil ? store.bots.first { $0.id == c.bot } : nil } }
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
                if let chat {
                    TogetherBar(chat: chat, store: store, api: api, me: me.id, people: people, failed: { error = $0 })
                }
                if let pinned = chat?.pinned {
                    pinnedBar(pinned)
                }
                messageList
            }
            TypingLine(store: store)
            threadLines
            backgroundLines
            waitingLines
            if let w = store.live?.writing { WritingLines(writing: w) }
            if let bot, chat?.group == nil, bot.owner == nil || bot.owner == me.id {
                BrowserCard(store: store, api: api, bot: bot, send: sendAlone).id(store.chat)
            }
            if pair == nil, liveCall?.over != false { QuickAnswers(store: store, send: sendAlone) }
            if pair != nil {
                closeBar
            } else if let liveCall, !liveCall.over {
                CallBar(call: liveCall)
            } else {
                composer
            }
        }
        // A plain ground, or the person's picture; the bot is named by its picture in the bar.
        .background { Ground(plain: Palette.background) }
        .modifier(ChatOver(view: self, asking: $asking, sheet: $sheet))
        .onChange(of: lastWord) { askNext() }
        .task(id: wantsSkills) {
            guard wantsSkills, skills.isEmpty, let bot, let read = try? await api.skills(bot: bot.id) else { return }
            skills = read
        }
        .pageBar("")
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
            } else if let chat, chat.group != nil {
                ToolbarItem(placement: .topBarTrailing) {
                    Button("Members", glyph: .panelRight) { open(.groupPanel(chat.id)) }
                }
            }
        }
    }

    /// Whether `m` follows `before` from the same bot or person, with nothing between them.
    func sameSender(_ before: ChatMessage, _ m: ChatMessage) -> Bool {
        guard before.event == nil, m.event == nil, m.replyTo == nil else { return false }
        switch (before.author, m.author) {
        case (.bot(let a), .bot(let b)): return a.id == b.id
        case (.person(let a), .person(let b)): return a.id == b.id
        default: return false
        }
    }

    /// The saved messages are still coming after the app started. A feed that never says it has caught up, or one that
    /// cannot connect, does not keep the chat hidden.
    var loading: Bool { !store.caughtUp && store.problem == nil && !waitedEnough }

    /// What the chat draws, a turn in pieces around the messages that came while it ran.
    var chatRows: ChatRows { store.rows { showAll || opened.contains($0) } }

    var messageList: some View {
        ScrollViewReader { proxy in
            ScrollView {
                // A plain stack, not a lazy one: a lazy list only guesses the height of rows it has not drawn, so
                // a long chat opened at its end landed past its rows and showed nothing until scrolled. The last
                // messages are drawn and measured; earlier ones come a page at a time.
                // Messages stand 12 apart where the sender changes and 4 apart in one sender's run (the run pulls up by
                // 8), as the desktop spaces them.
                VStack(alignment: .leading, spacing: 12) {
                    let laid = chatRows
                    let all = laid.messages + store.pending
                    if all.isEmpty && !store.liveOpen {
                        empty
                    }
                    if all.count > shown {
                        Button("Earlier messages", glyph: .arrowUp) { hold = .none; shown += Self.page }
                            .buttonStyle(SoftButton())
                            .frame(maxWidth: .infinity)
                    }
                    // A message that tells of what happened draws a line instead of a bubble, and some draw nothing.
                    let lines = Marks.lines(store.messages)
                    let speakers = Set(all.compactMap { m -> String? in if case .bot(let b) = m.author { b.id } else { nil } }).count
                    let rows = Array(all.suffix(shown).filter { $0.event == nil || lines.contains($0.id) })
                    let new = store.firstNew
                    ForEach(Array(rows.enumerated()), id: \.element.id) { i, m in
                        if let new, laid.line(over: new.id) == m.id, !new.whole { NewLine() }
                        // A line of what happened that shows nothing gets no date over it either.
                        let quiet = DayLine.needed(before: i > 0 ? rows[i - 1].createdAt : nil, at: m.createdAt)
                            && (m.event == nil || Marks.words(store.messages, at: store.messages.firstIndex { $0.id == m.id } ?? 0, live: store.liveOpen) != nil)
                        if quiet {
                            DayLine(at: m.createdAt)
                        }
                        if m.event != nil {
                            let at = store.messages.firstIndex { $0.id == m.id } ?? 0
                            if let words = Marks.words(store.messages, at: at, live: store.liveOpen) {
                                ChatMarkLine(message: m, words: words, store: store, api: api, openRoutine: openRoutine, openChat: openChat)
                                    .id(m.id)
                            }
                        } else {
                            let by: String? = if case .bot(let b) = m.author { b.id } else { nil }
                            MessageRow(message: m, me: me.id, group: store.openGroup, tint: tintHex, store: store, api: api, opened: $opened, showAll: showAll,
                                       namesBot: by.map { Marks.namesBot(chat: chat, bot: $0, speakers: speakers) } ?? false,
                                       pinned: chat?.pinned?.id,
                                       ownsServer: ownsServer,
                                       folds: laid.folding.contains(m.id),
                                       reply: { replying = $0; writing = true },
                                       failed: { error = $0 },
                                       said: { error = nil; said = $0 },
                                       ask: { asking = $0 },
                                       giveBack: { giveBack($0, to: m.chat) },
                                       openChat: { store.putChat($0); openChat($0.id) },
                                       reader: liveCall == nil ? reader : nil)
                                .id(m.id)
                                .background(lit == m.id ? Palette.brand.opacity(0.16) : .clear, in: RoundedRectangle(cornerRadius: 16))
                                .animation(motion(.easeInOut(duration: 0.3)), value: lit)
                                // One sender's messages one after another stand close, as a chat's do.
                                .padding(.top, i > 0 && !quiet && sameSender(rows[i - 1], m) ? -8 : 0)
                        }
                        if store.resumableTurn != nil, m.id == store.messages.last?.id {
                            Button("Continue") { run { try await api.continueTurn(chat: m.chat) } }
                                .buttonStyle(SoftButton())
                        }
                    }
                    // Drawn by a view of its own, the only one that reads the turn's words: the rows above are not
                    // drawn again for each word that streams in.
                    if store.liveOpen {
                        LiveTurnView(store: store, api: api, opened: $opened, showAll: showAll, after: rows.last) {
                            if lit == nil, atEnd, hold != .new { position.scrollTo(edge: .bottom) }
                        }
                    }
                    // A card the bot waits on whose turn is older than the messages read, so it is answered here too.
                    UnplacedCards(store: store, api: api, shown: Array(all.suffix(shown)))
                    if let said, error == nil {
                        Text(verbatim: said).font(.system(size: 14)).foregroundStyle(Palette.mutedText)
                            .frame(maxWidth: .infinity)
                            .multilineTextAlignment(.center)
                            .textSelection(.enabled)
                    }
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
                    Color.clear.frame(height: 1)
                }
                .padding(12)
            }
            // Opened at the end when nothing is new; earlier messages shown above keep the person's place.
            .scrollPosition($position)
            .defaultScrollAnchor(.bottom)
            .softTopEdge()
            .scrollDismissesKeyboard(.interactively)
            // A tap on the messages puts the keyboard away; the buttons among them still take theirs.
            .simultaneousGesture(TapGesture().onEnded { writing = false })
            // The chat shows its first new message when it opens, and its last one when none is new and when the person
            // starts to write.
            .onAppear {
                if store.jumpTo == nil { openList(proxy) } else { hold = .none; jump(proxy) }
            }
            // The messages of the time away may come after the chat shows. Someone who scrolled up meanwhile stays.
            .onChange(of: store.firstNew) {
                if store.jumpTo == nil, lit == nil, hold != .none || atEnd { openList(proxy) }
            }
            // The messages often come a moment after the chat opens, all at once: a scroll asked for in the same pass
            // as the list grows from nothing is lost, so it is asked for once that pass is over.
            .onScrollGeometryChange(for: CGFloat.self) { $0.contentSize.height } action: { _, _ in
                guard hold != .none, lit == nil else { return }
                DispatchQueue.main.async {
                    if lit == nil { keepHold(proxy) }
                }
            }
            // A drag of the person's own lets the list go; scrolls the app makes do not.
            .onScrollPhaseChange { _, phase in
                if phase == .interacting { hold = .none }
            }
            .onChange(of: writing) {
                if writing { hold = .end; withMotion { position.scrollTo(edge: .bottom) } }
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
                } else if lit == nil, (atEnd && hold != .new) || (new > old && store.pending.count > 0) {
                    if hold == .new { hold = .end }
                    position.scrollTo(edge: .bottom)
                }
            }
            .overlay(alignment: .bottomTrailing) {
                if !atEnd {
                    Button {
                        hold = .end
                        withMotion { position.scrollTo(edge: .bottom) }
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
                putBack(now.flatMap { store.asksSecret(in: $0) ? nil : store.takeDraft(of: $0) } ?? "")
            }
            .onChange(of: store.arrivedLate) { _, late in
                // It had reached the server: what was put back to be sent again goes, unless it was changed since; what
                // was written beside it stays.
                guard let late, late.chat == store.chat, late.files.allSatisfy(files.map(\.id).contains),
                      let rest = late.takenOut(of: draft) else { return }
                putBack(rest)
                files.removeAll { late.files.contains($0.id) }
                if replying?.id == late.replyTo { replying = nil }
                error = nil
            }
            .onAppear {
                if draft.isEmpty, let chat = store.chat, !store.asksSecret(in: chat) { putBack(store.takeDraft(of: chat)) }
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
                reader.stop()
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
            .environment(\.attachesChanged) { copy in
                files.append(copy)
                said = String(localized: "The changed copy goes with your next message. The file itself stays as it was.")
            }
            .task(id: store.chat) {
                let settings = try? await api.voiceSettings()
                canCall = !(settings?.live ?? "").isEmpty
                canDictate = !(settings?.transcription ?? "").isEmpty
            }
            // A message that never shows up, such as one of a chat that did not open, does not wait for ever.
            .task(id: store.jumpTo) {
                guard let target = store.jumpTo else { return }
                try? await Task.sleep(for: .seconds(5))
                if store.jumpTo == target { store.jumpTo = nil }
            }
        }
    }

    /// Holds the list where the chat opens: at its first new message, drawing enough earlier ones to include it, else at
    /// its end.
    func openList(_ proxy: ScrollViewProxy) {
        hold = store.firstNew == nil ? .end : .new
        if let new = store.firstNew, let at = store.messages.firstIndex(where: { $0.id == new.id }) {
            shown = max(shown, store.messages.count + store.pending.count - at + 1)
        }
        keepHold(proxy)
    }

    func keepHold(_ proxy: ScrollViewProxy) {
        switch hold {
        case .none: break
        case .end: position.scrollTo(edge: .bottom)
        case .new:
            guard let new = store.firstNew else { return }
            // A little under the top, so the end of what was read before stays in sight over the line.
            if new.whole { proxy.scrollTo(new.id, anchor: .top) } else { proxy.scrollTo(NewLine.id, anchor: UnitPoint(x: 0.5, y: 0.12)) }
        }
    }

    /// Brings the message a search result named into view: enough earlier messages are drawn to include it, the list
    /// scrolls to it and it is lit for a moment. It waits until the chat has the message.
    func jump(_ proxy: ScrollViewProxy) {
        guard let target = store.jumpTo else { return }
        let laid = chatRows
        guard let at = laid.row(of: target) else { return }
        let all = laid.messages + store.pending
        // A turn in pieces is found at its first.
        let row = all[at].id
        store.jumpTo = nil
        hold = .none
        shown = max(shown, all.count - at)
        lit = row
        Task {
            // The rows just added to the list need a moment to be measured before it can scroll to one.
            try? await Task.sleep(for: .milliseconds(100))
            withMotion { proxy.scrollTo(row, anchor: .center) }
            try? await Task.sleep(for: .seconds(2))
            if lit == row { lit = nil }
        }
    }

    /// Back to where the chat was opened from, as it is no longer in the list.
    func leave() { dismiss() }

    /// The way back from a chat between two bots, where the person reads but does not write.
    var closeBar: some View {
        Button("Close chat") { dismiss() }
            .buttonStyle(SoftButton())
            .frame(maxWidth: .infinity)
            .padding(.vertical, 16)
    }

    /// A chat with nothing in it yet: who it is with, toward the top so the keyboard leaves it in view.
    var empty: some View {
        VStack(spacing: 12) {
            if let chat, let group = chat.group {
                ClusterFace(bots: group.bots, size: 72)
                Text(chat.title).font(.system(size: 22, weight: .semibold)).foregroundStyle(Palette.foreground)
                Text(group.bots.map(\.name).joined(separator: ", "))
                    .font(.system(size: 16)).foregroundStyle(Palette.mutedText).multilineTextAlignment(.center)
            } else if let bot {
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
            if store.othersChat(store.chat) == nil {
                Button("Unpin", glyph: .x) {
                    if let chat = store.chat { run { try await api.pin(chat: chat, message: nil) } }
                }
                .labelStyle(.iconOnly)
                .foregroundStyle(Palette.mutedText)
            }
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
            commandLines
            nextLine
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
            Menu {
                Button("File", glyph: .file) { importing = true }
                // A picker inside a menu does not open; the menu's button opens it from the composer.
                Button("Photo", glyph: .image) { choosingPhotos = true }
                if canDictate, !voice.recording, !writingOut { Button("Dictate", glyph: .mic) { startDictating() } }
            } label: {
                Glyph.plus.image(24)
                    .foregroundStyle(Palette.mutedText)
                    .frame(width: 36, height: 36)
            }
            .accessibilityLabel(Text("Attach"))
            .disabled(secretQuestion != nil)
            Group {
                if voice.recording, let started = voice.started {
                    RecordingStrip(started: started, stopped: voice.stopped, muted: voice.muted, dictating: voice.dictating) { voice.cancel() }
                } else if secretQuestion != nil {
                    SecureField("Secret answer", text: $draft)
                } else {
                    let prompt: LocalizedStringKey = store.openGroup == nil ? "Message" : "Message · choose a bot with @"
                    TextField(prompt, text: $draft, axis: .vertical)
                        .lineLimit(1...6)
                        .onChange(of: draft) { draftChanged() }
                }
            }
            .focused($writing)
            .font(.system(size: 17))
            .foregroundStyle(Palette.foreground)
            .padding(.horizontal, 8)
            .padding(.vertical, 7)
            if writingOut {
                ProgressView().frame(width: 36, height: 36).accessibilityLabel(Text("Writing out what you said"))
            } else if voice.recording {
                Button { voice.dictating ? finishDictating() : sendVoice() } label: {
                    (voice.dictating ? Glyph.check : .arrowUp).image(22)
                        .foregroundStyle(tintHex == nil ? Palette.onPrimary : .white)
                        .frame(width: 36, height: 36)
                        .background(tintHex.map { Color(hex: $0) } ?? Palette.primary, in: Circle())
                }
                .accessibilityLabel(Text(voice.dictating ? "Add the words to the message" : "Send the voice note"))
            } else if store.liveOpen && !canSend {
                Button {
                    if let chat = store.chat { run { try await api.stop(chat: chat) } }
                } label: {
                    RoundedRectangle(cornerRadius: 2).fill(Palette.foreground).frame(width: 12, height: 12)
                        .frame(width: 36, height: 36)
                        .background(Palette.muted, in: Circle())
                }
                .accessibilityLabel(Text("Stop"))
            } else if !canSend && secretQuestion == nil {
                // Nothing written: the button records a voice note, which the bot reads as the words said.
                Button {
                    reader.stop()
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
        reader.stop()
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
        let answering = replying
        let ids = sending.map(\.id)
        draft = ""
        said = nil
        next = nil
        typingTold.sent()
        files = []
        replying = nil
        var parts: [Part] = text.isEmpty ? [] : [.text(PartText(text: text))]
        parts += sending.map { .file(PartFile(id: "", name: $0.name, mime: $0.mime, size: UInt64($0.data.count))) }
        let nonce = store.nonce(for: text, files: ids, replyTo: answering?.id, in: chat)
        store.addPending(ChatMessage(id: "pending-\(nonce)", chat: chat, author: .person(AuthorPerson(id: me.id, name: me.name)),
                                     parts: parts, createdAt: Int64(Date().timeIntervalSince1970 * 1000),
                                     turn: nil, clientNonce: nonce, status: .done))
        Task {
            do {
                // Each file goes up first; the message then names them.
                var uploaded: [String] = []
                for f in sending {
                    uploaded.append(try await api.upload(name: f.name, mime: f.mime, data: f.data).id)
                }
                _ = try await api.send(chat: chat, nonce: nonce, text: text, files: uploaded, replyTo: answering?.id)
                error = nil
                let open = store.chats.first { $0.id == chat }
                let bot = open.flatMap { c in store.bots.first { $0.id == c.bot } }
                // A group has no single bot to name; its title says whose turn it is.
                TurnActivity.start(chat: chat, bot: open?.group != nil ? open?.title ?? String(localized: "Group") : bot?.name ?? String(localized: "Bot"), api: api)
            } catch {
                guard store.couldNotSend(Unsent(chat: chat, nonce: nonce, text: text, files: ids, replyTo: answering?.id)) else { return }
                // What was written comes back to be sent again: into the field, after anything written since, or into
                // the draft of the chat it was written in when the person has moved to another.
                if store.chat == chat {
                    let now = draft.trimmingCharacters(in: .whitespacesAndNewlines)
                    if !text.isEmpty { putBack(now.isEmpty ? text : text + "\n\n" + draft) }
                    files = sending + files
                    replying = replying ?? answering
                } else if !text.isEmpty {
                    store.addToDraft(text, in: chat)
                }
                self.error = String(localized: "Could not send the message: \(error.localizedDescription)")
            }
        }
    }

    /// Sends words written over the bot's browser as their own message: what is in the field, its files and its reply
    /// stay. A card the bot waits on is answered here, so the words join the field instead.
    func sendAlone(_ words: String) {
        let begun = draft.trimmingCharacters(in: .whitespacesAndNewlines)
        if store.waitingCard != nil {
            draft = begun.isEmpty ? words : begun + "\n\n" + words
            return
        }
        let kept = (draft, files, replying)
        (draft, files, replying) = (words, [], nil)
        send()
        (draft, files, replying) = kept
    }

    /// Sends the voice note being recorded, as the message's one file.
    func sendVoice() {
        switch voice.finish() {
        case .note(let name, let data):
            files.append(Picked(name: name, mime: "audio/mp4", data: data))
            send()
        case .silent:
            error = String(localized: "Nothing was heard in the voice note, so it was not sent.")
        case .muted:
            error = String(localized: "No sound came from the microphone, so the voice note was not sent. Check that it is not muted and that nothing else is using it.")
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

/// The turn being written in the open chat. It alone reads the turn's words, so only it is drawn again as they stream
/// in; `grew` follows each change, to keep the chat at its end.
struct LiveTurnView: View {
    let store: ChatStore
    let api: Api
    @Binding var opened: Set<String>
    let showAll: Bool
    /// The message shown last above the turn: a turn of the bot that wrote it continues its run and stands close.
    let after: ChatMessage?
    let grew: () -> Void

    var body: some View {
        if let live = store.live {
            let joins = if let after, after.event == nil, case .bot(let b) = after.author { b.id == live.bot } else { false }
            PartsView(chat: store.chat ?? "", turn: live.turn, parts: store.liveRest, writing: true, summingUp: live.summingUp, store: store, api: api, opened: $opened, showAll: showAll,
                      bot: store.bots.first { $0.id == live.bot }, whole: live.parts)
                .padding(.top, joins ? -8 : 0)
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
