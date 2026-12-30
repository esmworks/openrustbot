import Charts
import OrbKit
import SwiftUI

struct MessageRow: View {
    let message: ChatMessage
    let me: String
    /// In a group chat every message names who wrote it.
    let group: GroupInfo?
    /// The bot's colour, `#rrggbb`, under the person's own messages; the brand's in a group.
    let tint: String?
    let store: ChatStore
    let api: Api
    @Binding var opened: Set<String>
    let showAll: Bool
    /// A bot's message names its bot where that is not plain from the chat (`Marks.namesBot`).
    var namesBot = false
    /// The message pinned over the chat, if any.
    var pinned: String? = nil
    /// Whether the person owns the server, and so may report an answer that failed.
    var ownsServer = false
    /// Whether the button that opens the turn's steps stands over this row: a turn drawn in pieces has it once.
    var folds = false
    /// Answers the message: the composer shows it, and the next message names it.
    var reply: (ChatMessage) -> Void = { _ in }
    /// Says what went wrong with an action on the message.
    var failed: (String) -> Void = { _ in }

    /// The emoji offered on a bot's message.
    static let reactions = ["👍", "❤️", "😂", "🎉", "🙏", "👎"]

    /// A delete is asked once more, since it cannot be undone.
    @State private var deleting = false

    /// The saved message the row draws, which actions are for: the row may be a piece of it. None while its turn runs.
    var saved: ChatMessage? {
        guard let id = TurnPieces.saved(row: message.id) else { return nil }
        return id == message.id ? message : store.messages(of: message.chat).first { $0.id == id }
    }

    var body: some View {
        content
            .contextMenu { if message.event == nil && !message.id.hasPrefix("pending-") { actions } }
            .confirmationDialog(String(localized: "Delete the message"), isPresented: $deleting, titleVisibility: .visible) {
                Button(String(localized: "Delete"), role: .destructive) { act { try await api.deleteMessage(message.id) } }
            } message: {
                Text("Delete this message from the chat? The part the bot has already read stays with the bot.")
            }
    }

    /// What can be done with the message: copy it, answer it, react to a bot's, pin it, and delete it.
    @ViewBuilder var actions: some View {
        let words = plain(message.parts)
        if !words.isEmpty {
            Button("Copy", glyph: .copy) { UIPasteboard.general.string = words }
        }
        // The server takes a reply to a bot's message only: it is the bot that is shown which words are answered.
        if case .bot = message.author, var answered = saved {
            Button("Reply", glyph: .reply) {
                // Named by the words pressed, when the row is a piece of the answer.
                answered.parts = message.parts
                reply(answered)
            }
        }
        // In someone else's shared chat, what changes the chat or the bot is theirs.
        if let saved, store.othersChat(message.chat) == nil { ownerActions(saved) }
    }

    @ViewBuilder func ownerActions(_ message: ChatMessage) -> some View {
        if case .bot = message.author {
            Menu {
                ForEach(Self.reactions, id: \.self) { emoji in
                    Button(emoji) { act { try await api.react(message: message.id, emoji: emoji) } }
                }
                if message.reaction != nil {
                    Button("Remove reaction", glyph: .x) { act { try await api.react(message: message.id, emoji: nil) } }
                }
            } label: {
                Label { Text("React") } icon: { Glyph.smilePlus.image() }
            }
        }
        if case .system = message.author {} else {
            if pinned == message.id {
                Button("Unpin", glyph: .pinOff) { act { try await api.pin(chat: message.chat, message: nil) } }
            } else {
                Button("Pin", glyph: .pin) { act { try await api.pin(chat: message.chat, message: message.id) } }
            }
        }
        if case .person(let who) = message.author, who.id == me {
            Button("Delete", glyph: .trash, role: .destructive) { deleting = true }
        }
    }

    func act(_ work: @escaping @Sendable () async throws -> Void) {
        Task {
            do { try await work() } catch { failed(error.localizedDescription) }
        }
    }

    @ViewBuilder var content: some View {
        switch message.author {
        case .person(let who) where who.id != me && (group != nil || store.chats.first { $0.id == message.chat }?.owner != nil):
            // Another person of the group or the shared chat: on the left, with their name.
            VStack(alignment: .leading, spacing: 4) {
                Text(who.name).font(.system(size: 15, weight: .semibold)).foregroundStyle(Palette.mutedText)
                Bubble { Text(plain(message.parts)) }
            }
        case .person:
            VStack(alignment: .trailing, spacing: 4) {
                if let quoted = message.replyTo {
                    Quote(text: quoted.text)
                }
                own
                // The bot's emoji on the person's words; only the bot takes it off.
                if let emoji = message.reaction {
                    Text(verbatim: emoji).font(.system(size: 17)).padding(.horizontal, 10).frame(height: 30).background(Palette.muted, in: Capsule())
                        .accessibilityLabel(Text("The bot reacted with \(emoji)"))
                }
            }
            .frame(maxWidth: .infinity, alignment: .trailing)
        case .system:
            // The server's own line, such as why the bots stopped handing work to each other.
            Text(plain(message.parts))
                .font(.system(size: 13))
                .foregroundStyle(Palette.mutedText)
                .multilineTextAlignment(.center)
                .frame(maxWidth: .infinity)
        default:
            VStack(alignment: .leading, spacing: 8) {
                if namesBot, case .bot(let who) = message.author {
                    let bot = store.bots.first { $0.id == who.id }
                    let member = group?.bots.first { $0.id == who.id }
                    WhoLine(id: who.id, name: bot?.name ?? who.name, avatar: bot?.avatar ?? member?.avatar, color: bot?.color ?? member?.color)
                }
                PartsView(chat: message.chat, turn: message.turn ?? message.id, parts: message.parts, writing: false, store: store, api: api, opened: $opened, showAll: showAll, folds: folds)
                if let emoji = message.reaction {
                    Button { act { try await api.react(message: message.id, emoji: nil) } } label: {
                        Text(verbatim: emoji).font(.system(size: 17)).padding(.horizontal, 10).frame(height: 30).background(Palette.muted, in: Capsule())
                    }
                    .accessibilityLabel(Text("Remove reaction"))
                }
                switch message.status {
                case .interrupted: note(String(localized: "The reply was interrupted: the server restarted."))
                case .stopped: note(String(localized: "Stopped."))
                case .failed: FailedAnswer(message: message, owner: ownsServer, api: api)
                default: EmptyView()
                }
            }
        }
    }

    /// The person's own words, in a bubble of the bot's colour.
    var own: some View {
        Text(plain(message.parts))
            .font(.system(size: 17))
            .lineSpacing(5)
            .foregroundStyle(.white)
            .textSelection(.enabled)
            .padding(.horizontal, 16)
            .padding(.vertical, 10)
            .background(darkened(hex: tint ?? "#4F6BED", keep: 0.82), in: RoundedRectangle(cornerRadius: 24))
            .opacity(message.id.hasPrefix("pending-") ? 0.6 : 1)
            .containerRelativeFrame(.horizontal, alignment: .trailing) { width, _ in width * 0.8 }
            .frame(maxWidth: .infinity, alignment: .trailing)
    }

    func note(_ text: String) -> some View {
        Text(text).font(.system(size: 15)).foregroundStyle(Palette.mutedText).padding(.horizontal, 8)
    }
}

/// A bot's words, on the answers' grey ground.
struct Bubble<Content: View>: View {
    @ViewBuilder let content: Content

    var body: some View {
        content
            .font(.system(size: 17))
            .lineSpacing(4)
            .foregroundStyle(Palette.foreground)
            .tint(Palette.brand)
            .textSelection(.enabled)
            .padding(.horizontal, 20)
            .padding(.vertical, 16)
            .background(Palette.bubble, in: RoundedRectangle(cornerRadius: 24))
    }
}

struct PartsView: View {
    /// The chat the parts were written in.
    let chat: String
    let turn: String
    let parts: [Part]
    let writing: Bool
    /// The turn waits while its bot sums the conversation up.
    var summingUp = false
    let store: ChatStore
    let api: Api
    @Binding var opened: Set<String>
    let showAll: Bool
    /// The bot whose turn runs, whose face stands beside what it is doing.
    var bot: Bot? = nil
    /// The whole turn that runs, when `parts` are only what it wrote last: the step it is at may have begun before.
    var whole: [Part]? = nil
    var folds = false

    var open: Bool { showAll || opened.contains(turn) }

    var body: some View {
        let keep = Focus.kept(parts, running: writing)
        // The parts stand close, as one sender's messages do in a chat.
        VStack(alignment: .leading, spacing: 4) {
            // A running turn shows only what it is doing; its steps open once it has answered.
            if !showAll, !writing, folds {
                let title: LocalizedStringKey = open ? "Answer only" : "Whole conversation"
                Button {
                    if open { opened.remove(turn) } else { opened.insert(turn) }
                } label: {
                    Label(title, glyph: open ? .chevronUp : .chevronDown, size: 16)
                        .font(.system(size: 13))
                        .foregroundStyle(Palette.mutedText)
                        .padding(.horizontal, 8)
                        .padding(.vertical, 4)
                }
            }
            ForEach(Array(parts.enumerated()), id: \.offset) { i, part in
                switch part {
                case .text(let t):
                    if open || keep[i], !t.text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty {
                        Bubble { BotWords(text: t.text).opensLinks(chat: chat, api: api) }
                    }
                case .tool(let t):
                    if open {
                        VStack(alignment: .leading, spacing: 2) {
                            Label(t.title.flatMap { $0.isEmpty ? nil : $0 } ?? t.name, glyph: icon(t.status), size: 16)
                                .font(.system(size: 13))
                                .foregroundStyle(t.status == .failed ? Palette.destructive : Palette.mutedText)
                                .lineLimit(2)
                            // Why it failed, in the tool's words, under the step.
                            if t.status == .failed, let error = t.error {
                                Text(verbatim: error)
                                    .font(.system(size: 12))
                                    .foregroundStyle(Palette.mutedText)
                                    .lineLimit(3)
                                    .padding(.leading, 22)
                            }
                        }
                        .padding(.horizontal, 8)
                    }
                case .thought(let t):
                    if open, !t.text.isEmpty {
                        Text(t.text)
                            .font(.system(size: 15))
                            .foregroundStyle(Palette.mutedText)
                            .padding(.horizontal, 14)
                            .padding(.vertical, 10)
                            .background(Palette.muted, in: RoundedRectangle(cornerRadius: 16))
                    }
                case .file(let f):
                    FileChip(file: f, api: api)
                case .card(let c):
                    if let card = store.cards[c.id] {
                        // Known by the card and not by its place: another card there must not take over what was
                        // written on this one, a password least of all.
                        CardView(card: card, api: api, store: store).id(card.id)
                    }
                case .message:
                    // The message that came there is a row of its own (`TurnPieces`).
                    EmptyView()
                case .replies, .unknown:
                    // The phone does not offer a bot's quick answers yet; the person writes theirs.
                    EmptyView()
                case .proof:
                    // What the turn did stays out of the chat: the answer says what matters, and a line of file
                    // names under every bubble only made the chat busy.
                    EmptyView()
                }
            }
            if writing {
                WorkingLine(bot: bot, doing: summingUp ? Doing.summingUp : Doing.of(whole ?? parts))
            }
        }
        .frame(maxWidth: .infinity, alignment: .leading)
    }

    func icon(_ status: ToolStatus) -> Glyph {
        switch status {
        case .running: .terminal
        case .completed: .check
        case .failed: .x
        case .unknown: .circleQuestionMark
        }
    }
}

/// A bot's card: questions or a form to answer here, or a status. Once closed it stays, read-only.
struct CardView: View {
    let card: Card
    let api: Api
    /// The chat's store, where there is one: an items card sends nothing while another card waits.
    var store: ChatStore? = nil
    @State private var chosen: [String: Set<String>] = [:]
    @State private var written: [String: String] = [:]
    @State private var busy = false
    @State private var error: String?

    var body: some View {
        VStack(alignment: .leading, spacing: 10) {
            switch card.spec {
            case .question(let q):
                ForEach(q.questions, id: \.id) { question($0, alone: q.questions.count == 1) }
            case .form(let f):
                Text(f.title).font(.system(size: 17, weight: .semibold))
                ForEach(f.fields, id: \.id) { field($0) }
                if let total = f.total {
                    LabeledContent(total.label, value: sum(total.of))
                        .font(.system(size: 15, weight: .semibold))
                }
            case .status(let s):
                Label(s.title, glyph: s.progress == .done ? .circleCheck : s.progress == .failed ? .circleX : .clock)
                    .font(.system(size: 17, weight: .semibold))
                if let text = s.text { Text(text).font(.system(size: 15)).foregroundStyle(Palette.mutedText) }
            case .page(let p):
                // The page opens in the browser; its link opens that page and its data only.
                if let url = webLink(p.link, relativeTo: api.endpoint.base) {
                    Link(destination: url) { Label(p.title, glyph: .externalLink) }
                        .font(.system(size: 17, weight: .semibold))
                } else {
                    Label(p.title, glyph: .layoutGrid).font(.system(size: 17, weight: .semibold))
                }
            case .stats(let st):
                if let title = st.title { Text(title).font(.system(size: 17, weight: .semibold)) }
                LazyVGrid(columns: [GridItem(.adaptive(minimum: 130), alignment: .topLeading)], alignment: .leading, spacing: 12) {
                    ForEach(Array(st.stats.enumerated()), id: \.offset) { _, stat in statTile(stat) }
                }
            case .chart(let c):
                Text(c.title).font(.system(size: 17, weight: .semibold))
                if c.chart == .donut, let s = c.series.first { donut(c, s) } else { chart(c) }
            case .timeline(let tl):
                Text(tl.title).font(.system(size: 17, weight: .semibold))
                if let day = tl.day { Text(day).font(.system(size: 15)).foregroundStyle(Palette.mutedText) }
                ForEach(Array(tl.events.enumerated()), id: \.offset) { _, e in
                    HStack(alignment: .top, spacing: 10) {
                        RoundedRectangle(cornerRadius: 2).fill(Palette.chart(e.color)).frame(width: 4)
                        VStack(alignment: .leading, spacing: 2) {
                            Text(e.end.map { "\(e.start)–\($0)" } ?? e.start)
                                .font(.system(size: 13).monospacedDigit()).foregroundStyle(Palette.mutedText)
                            Text(e.label).font(.system(size: 15, weight: .medium))
                            if let d = e.detail { Text(d).font(.system(size: 13)).foregroundStyle(Palette.mutedText) }
                        }
                    }
                    .fixedSize(horizontal: false, vertical: true)
                }
            case .items(let it):
                ItemsCard(spec: it, card: card.id, chat: card.chat, api: api, store: store)
            case .connect(let c):
                ConnectCard(spec: c, api: api)
            case .unknown:
                Text("A card this app cannot show.").font(.system(size: 15)).foregroundStyle(Palette.mutedText)
            }
            if let text = card.answer?.text {
                Text("Answered in the chat: \(text)").font(.system(size: 15)).foregroundStyle(Palette.mutedText)
            }
            footer
        }
        .padding(16)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(Palette.card, in: RoundedRectangle(cornerRadius: 20))
        .overlay(RoundedRectangle(cornerRadius: 20).stroke(waiting ? Palette.brand.opacity(0.3) : Palette.border, lineWidth: 1))
        // What was filled in goes into the store as it is written: the card's own copy goes with the chat's screen.
        .onAppear {
            guard waiting, let kept = store?.answers(on: card.id) else { return }
            chosen.merge(kept.chosen) { _, kept in kept }
            written.merge(kept.written) { _, kept in kept }
        }
        .onChange(of: chosen) { keepAnswers() }
        .onChange(of: written) { keepAnswers() }
    }

    func keepAnswers() {
        store?.keepAnswers(CardAnswers(chosen: chosen, written: written), on: card)
    }

    var waiting: Bool { card.state == .pending && othersAnswer == nil }

    /// Who may answer the card, when that is someone else.
    var othersAnswer: String? { store?.othersToAnswer(card) }

    @ViewBuilder func statTile(_ stat: CardStat) -> some View {
        VStack(alignment: .leading, spacing: 2) {
            Text(stat.label).font(.system(size: 13)).foregroundStyle(Palette.mutedText)
            Text(stat.value).font(.system(size: 22, weight: .semibold).monospacedDigit())
            if let delta = stat.delta {
                let tint = stat.trend == .up ? Palette.success : stat.trend == .down ? Palette.destructive : Palette.mutedText
                Label(delta, glyph: stat.trend == .up ? .trendingUp : stat.trend == .down ? .trendingDown : .moveRight, size: 16)
                    .font(.system(size: 13, weight: .medium)).foregroundStyle(tint)
            }
            if let caption = stat.caption { Text(caption).font(.system(size: 13)).foregroundStyle(Palette.mutedText) }
        }
    }

    /// Bars side by side, or lines, one value per label in each series; a gap stays a gap.
    @ViewBuilder func chart(_ c: CardSpecChart) -> some View {
        let points: [(series: Int, label: String, value: Double)] = c.series.enumerated().flatMap { i, s in
            zip(c.labels, s.values).compactMap { label, v in v.map { (i, label, $0) } }
        }
        Chart(Array(points.enumerated()), id: \.offset) { _, p in
            let name = c.series[p.series].label
            if c.chart == .line {
                LineMark(x: .value("", p.label), y: .value(c.unit ?? "", p.value))
                    .foregroundStyle(by: .value("", name))
                    .symbol(by: .value("", name))
            } else {
                BarMark(x: .value("", p.label), y: .value(c.unit ?? "", p.value))
                    .foregroundStyle(by: .value("", name))
                    .position(by: .value("", name))
            }
        }
        .chartForegroundStyleScale(domain: c.series.map(\.label), range: c.series.map { Palette.chart($0.color) })
        .chartLegend(c.series.count > 1 ? .visible : .hidden)
        .frame(height: 200)
    }

    /// The shares of one series as a ring, its total in the middle, and each slice's label, share and value beside it.
    @ViewBuilder func donut(_ c: CardSpecChart, _ s: ChartSeries) -> some View {
        let order = ["blue", "orange", "aqua", "yellow", "magenta", "green", "violet", "red"]
        let slices: [(label: String, value: Double, color: String)] = c.labels.enumerated().map { i, label in
            let v = i < s.values.count ? (s.values[i] ?? 0) : 0
            let color = i < (s.colors ?? []).count ? (s.colors ?? [])[i] : order[i % order.count]
            return (label, max(v, 0), color)
        }
        let total = slices.reduce(0) { $0 + $1.value }
        let unit = c.unit.map { " \($0)" } ?? ""
        HStack(alignment: .center, spacing: 16) {
            Chart(Array(slices.enumerated()), id: \.offset) { _, slice in
                SectorMark(angle: .value("", slice.value), innerRadius: .ratio(0.66), angularInset: 1)
                    .foregroundStyle(Palette.chart(slice.color))
            }
            .chartLegend(.hidden)
            .frame(width: 120, height: 120)
            .overlay {
                VStack(spacing: 0) {
                    Text(total.formatted(.number.precision(.fractionLength(0...2)))).font(.system(size: 17, weight: .semibold))
                    if let u = c.unit { Text(u).font(.system(size: 12)).foregroundStyle(Palette.mutedText) }
                }
            }
            VStack(alignment: .leading, spacing: 6) {
                ForEach(Array(slices.enumerated()), id: \.offset) { _, slice in
                    HStack(spacing: 8) {
                        RoundedRectangle(cornerRadius: 3).fill(Palette.chart(slice.color)).frame(width: 10, height: 10)
                        Text(slice.label).font(.system(size: 15)).lineLimit(1)
                        Spacer(minLength: 4)
                        if total > 0 {
                            Text("\(Int((slice.value / total * 100).rounded()))%").font(.system(size: 13)).foregroundStyle(Palette.mutedText)
                        }
                        Text(slice.value.formatted(.number.precision(.fractionLength(0...2))) + unit)
                            .font(.system(size: 15, weight: .medium).monospacedDigit())
                    }
                }
            }
        }
    }

    /// The form's total: its number fields as written now, or as sent once answered.
    func sum(_ ids: [String]) -> String {
        let total = ids.reduce(0.0) { total, id in
            let written = waiting ? binding(id).wrappedValue : (card.answer?.values?.first { $0.id == id }?.values.first ?? "")
            return total + (number(written) ?? 0)
        }
        return total.formatted(.number.precision(.fractionLength(0...2)))
    }

    /// A number as people write it: whichever of a comma and a point comes last is the decimal mark (`1.250,75`,
    /// `1,250.75`), as the server reads it.
    func number(_ written: String) -> Double? {
        var w = written.filter { !$0.isWhitespace }
        let comma = w.lastIndex(of: ","), point = w.lastIndex(of: ".")
        switch (comma, point) {
        case let (c?, p?) where c > p: w = w.replacingOccurrences(of: ".", with: "").replacingOccurrences(of: ",", with: ".")
        case (_?, _?): w = w.replacingOccurrences(of: ",", with: "")
        case (_?, nil): w = w.replacingOccurrences(of: ",", with: ".")
        default: break
        }
        return Double(w).flatMap { $0.isFinite ? $0 : nil }
    }

    @ViewBuilder func question(_ q: CardQuestion, alone: Bool) -> some View {
        Text(shownWords(q.question)).font(.system(size: 17, weight: .semibold))
        if let d = q.detail {
            if d.count > LongDetail.from { LongDetail(words: d) } else { Text(shownWords(d)).font(.system(size: 15)).foregroundStyle(Palette.mutedText) }
        }
        let options = q.options ?? []
        let given = card.answer?.values?.first { $0.id == q.id }?.values ?? []
        if !options.isEmpty {
            ForEach(options, id: \.id) { o in
                let on = waiting ? chosen[q.id, default: []].contains(o.id) : given.contains(o.id)
                // An approval's refusal reads as one (its options are allow, deny and always).
                Button(role: q.id == "approval" && o.id == "deny" ? .destructive : nil) {
                    if alone && q.multiple != true {
                        answer([CardValue(id: q.id, values: [o.id])])
                    } else if q.multiple == true {
                        chosen[q.id, default: []].formSymmetricDifference([o.id])
                    } else {
                        chosen[q.id] = [o.id]
                    }
                } label: {
                    VStack(alignment: .leading, spacing: 2) {
                        Label(o.label, glyph: on ? .circleCheck : .circle)
                        if let d = o.description { Text(d).font(.system(size: 14)).foregroundStyle(Palette.mutedText) }
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                }
                .buttonStyle(OptionButton(on: on))
                .disabled(!waiting || busy)
            }
        } else if q.secret == true {
            if waiting {
                Text("Secret question: write the answer in the field below; it is not saved as a message.").font(.system(size: 15)).foregroundStyle(Palette.mutedText)
            } else if card.state == .answered {
                Text(verbatim: "••••").foregroundStyle(Palette.mutedText)
            }
        } else if waiting {
            TextField("Answer", text: binding(q.id), axis: .vertical)
                .modifier(CardField())
        } else if let text = given.first {
            Text(text).foregroundStyle(Palette.mutedText)
        }
    }

    /// A form with a password field: a site's sign-in.
    var signIn: Bool {
        if case .form(let f) = card.spec { return f.fields.contains { $0.secret == true } }
        return false
    }

    @ViewBuilder func field(_ f: FormField) -> some View {
        let label = f.label + (f.required == true ? " *" : "")
        let given = card.answer?.values?.first { $0.id == f.id }?.values.first
        if !waiting {
            // A password is never shown back: only that one was given.
            LabeledContent(label, value: f.secret == true ? (card.state == .answered ? "••••••••" : "—") : (given ?? "—"))
        } else if f.secret == true {
            VStack(alignment: .leading, spacing: 4) {
                Text(label).font(.system(size: 15, weight: .medium)).foregroundStyle(Palette.mutedText)
                SecureField(f.placeholder ?? "", text: binding(f.id))
                    .textContentType(.password)
                    .modifier(CardField())
            }
        } else if f.kind == .select {
            Picker(label, selection: binding(f.id)) {
                Text("Choose").tag("")
                ForEach(f.options ?? [], id: \.self) { Text($0).tag($0) }
            }
        } else {
            VStack(alignment: .leading, spacing: 4) {
                Text(label).font(.system(size: 15, weight: .medium)).foregroundStyle(Palette.mutedText)
                TextField(f.kind == .date ? "2026-12-31" : (f.placeholder ?? ""), text: binding(f.id), axis: f.kind == .textarea ? .vertical : .horizontal)
                    .lineLimit(f.kind == .textarea ? 3...8 : 1...1)
                    .keyboardType(f.kind == .number ? .decimalPad : .default)
                    // Beside a password the field is a username: written as it is, not capitalised or corrected.
                    .textInputAutocapitalization(signIn ? .never : .sentences)
                    .autocorrectionDisabled(signIn)
                    .modifier(CardField())
            }
        }
    }

    @ViewBuilder var footer: some View {
        switch card.state {
        case .pending where othersAnswer != nil:
            Text("Only the chat's owner can answer this.").font(.system(size: 15)).foregroundStyle(Palette.mutedText)
        case .pending:
            let single: Bool = {
                if case .question(let q) = card.spec, q.questions.count == 1, q.questions[0].multiple != true,
                   !(q.questions[0].options ?? []).isEmpty || q.questions[0].secret == true { return true }
                return false
            }()
            HStack {
                if !single {
                    Button(submitLabel) { answer(values()) }
                        .buttonStyle(PrimaryButton())
                }
                Button("Skip") { run { _ = try await api.skipCard(card.id) } }
                    .buttonStyle(SoftButton())
            }
            .disabled(busy)
            if let error { Text(error).font(.system(size: 15)).foregroundStyle(Palette.destructive) }
        case .skipped:
            Text("Skipped.").font(.system(size: 15)).foregroundStyle(Palette.mutedText)
        case .expired:
            Text("Closed before an answer came.").font(.system(size: 15)).foregroundStyle(Palette.mutedText)
        default:
            EmptyView()
        }
    }

    var submitLabel: String {
        if case .form(let f) = card.spec, let s = f.submit { return s }
        return String(localized: "Send")
    }

    func binding(_ id: String) -> Binding<String> {
        Binding(get: { written[id] ?? initial(id) }, set: { written[id] = $0 })
    }

    func initial(_ id: String) -> String {
        if case .form(let f) = card.spec { return f.fields.first { $0.id == id }?.value ?? "" }
        return ""
    }

    func values() -> [CardValue] {
        switch card.spec {
        case .question(let q):
            return q.questions.map { q in
                (q.options ?? []).isEmpty
                    ? CardValue(id: q.id, values: [written[q.id] ?? ""])
                    : CardValue(id: q.id, values: (q.options ?? []).map(\.id).filter { chosen[q.id, default: []].contains($0) })
            }
        case .form(let f):
            return f.fields.map { CardValue(id: $0.id, values: [written[$0.id] ?? $0.value ?? ""]) }
        default:
            return []
        }
    }

    func answer(_ values: [CardValue]) {
        run { _ = try await api.answerCard(card.id, values: values) }
    }

    func run(_ work: @escaping @Sendable () async throws -> Void) {
        busy = true
        Task {
            do {
                try await work()
                error = nil
            } catch {
                self.error = error.localizedDescription
            }
            busy = false
        }
    }
}

/// One of a question's answers: a row that shows whether it is chosen.
struct OptionButton: ButtonStyle {
    let on: Bool

    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .font(.system(size: 16))
            .foregroundStyle(Palette.foreground)
            .padding(.horizontal, 14)
            .padding(.vertical, 10)
            .frame(maxWidth: .infinity, alignment: .leading)
            .background(configuration.isPressed ? Palette.accent : on ? Palette.muted : .clear, in: RoundedRectangle(cornerRadius: 12))
            .overlay(RoundedRectangle(cornerRadius: 12).stroke(on ? Palette.foreground.opacity(0.4) : Palette.border, lineWidth: 1))
            // The whole framed row takes the press: on its clear ground only the words and the circle did, so a press
            // beside them, where the row looks just as pressable, did nothing.
            .contentShape(RoundedRectangle(cornerRadius: 12))
    }
}

/// A text field inside a card.
struct CardField: ViewModifier {
    func body(content: Content) -> some View {
        content
            .font(.system(size: 17))
            .padding(.horizontal, 14)
            .padding(.vertical, 10)
            .background(Palette.background, in: RoundedRectangle(cornerRadius: 12))
            .overlay(RoundedRectangle(cornerRadius: 12).stroke(Palette.outline, lineWidth: 1))
    }
}

func plain(_ parts: [Part]) -> String {
    parts.compactMap {
        switch $0 {
        case .text(let t): t.text.trimmingCharacters(in: .whitespacesAndNewlines)
        case .file(let f): isVoiceNote(f.name) ? "🎙 " + String(localized: "Voice note") : "📎 \(f.name)"
        default: nil
        }
    }.joined(separator: "\n")
}

/// A file sent in the chat. A tap fetches it and shows it with Quick Look, which can also share it or save it to Files.
struct FileChip: View {
    let file: PartFile
    let api: Api
    @State private var shown: URL?
    @State private var fetching = false
    @State private var failed: String?

    var body: some View {
        Button { Task { await open() } } label: {
            HStack(spacing: 8) {
                Group {
                    if fetching { ProgressView().controlSize(.small) } else { (isVoiceNote(file.name) ? Glyph.mic : Glyph.file).image() }
                }
                .frame(width: 32, height: 32)
                .background(Palette.muted, in: RoundedRectangle(cornerRadius: 9))
                VStack(alignment: .leading, spacing: 0) {
                    Text(verbatim: isVoiceNote(file.name) ? String(localized: "Voice note") : file.name).font(.system(size: 16)).lineLimit(1)
                    Text(verbatim: failed ?? ByteCountFormatter.string(fromByteCount: Int64(file.size), countStyle: .file))
                        .font(.system(size: 13))
                        .foregroundStyle(failed == nil ? Palette.mutedText : Palette.destructive)
                        .lineLimit(2)
                }
            }
            .foregroundStyle(Palette.foreground)
            .padding(5)
            .padding(.trailing, 8)
            .overlay(RoundedRectangle(cornerRadius: 14).stroke(Palette.border, lineWidth: 1))
        }
        .buttonStyle(.plain)
        .disabled(fetching)
        .filePreview($shown)
    }

    /// Fetches the file into a folder of its own under its name, which Quick Look shows and shares it by.
    func open() async {
        fetching = true
        failed = nil
        defer { fetching = false }
        do {
            let folder = FileManager.default.temporaryDirectory.appendingPathComponent("files", isDirectory: true).appendingPathComponent(file.id, isDirectory: true)
            let name = (file.name as NSString).lastPathComponent
            let at = folder.appendingPathComponent(name.isEmpty || name == "." || name == ".." ? "file" : name)
            if !FileManager.default.fileExists(atPath: at.path) {
                let data = try await api.download(file: file.id)
                try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
                try data.write(to: at, options: .atomic)
            }
            shown = at
        } catch {
            failed = error.localizedDescription
        }
    }
}

/// The start of another message's words, shown above the one that names it.
struct Quote: View {
    let text: String

    var body: some View {
        HStack(spacing: 8) {
            RoundedRectangle(cornerRadius: 1.5).fill(Palette.mutedText.opacity(0.5)).frame(width: 3)
            Text(verbatim: text).font(.system(size: 14)).foregroundStyle(Palette.mutedText).lineLimit(2)
        }
        .fixedSize(horizontal: false, vertical: true)
        .padding(.horizontal, 4)
    }
}

/// What a running turn is doing, in a few plain words rather than a tool's name.
enum Doing {
    static var summingUp: LocalizedStringKey { "Summing up the conversation, this can take a minute or two" }

    static func of(_ parts: [Part]) -> LocalizedStringKey {
        if let tool = Focus.step(parts) == nil ? nil : runningTool(parts) { return words(for: tool) }
        if case .text(let t)? = parts.last, !t.text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty { return "Writing" }
        return "Thinking"
    }

    static func runningTool(_ parts: [Part]) -> String? {
        for part in parts.reversed() { if case .tool(let t) = part { return t.status == .running ? t.name : nil } }
        return nil
    }

    /// Claude Code's, Codex's and the other agents' tool names, by what they do.
    static func words(for name: String) -> LocalizedStringKey {
        let n = name.lowercased()
        if n.hasPrefix("mcp__") { return "Using its tools" }
        switch n {
        case "read", "glob", "grep", "ls", "notebookread", "read_file", "list_dir", "list_directory", "view", "find", "search_files":
            return "Reading files"
        case "edit", "multiedit", "write", "notebookedit", "apply_patch", "write_file", "edit_file", "create_file":
            return "Editing files"
        case "bash", "bashoutput", "killshell", "shell", "exec_command", "local_shell", "run_command", "terminal":
            return "Running a command"
        case "websearch", "webfetch", "web_search", "web_fetch", "fetch":
            return "Searching the web"
        case "todowrite", "update_plan", "exitplanmode":
            return "Planning"
        default:
            return "Working"
        }
    }
}

/// A running turn's line: the bot's face and what it is doing, breathing while it works.
struct WorkingLine: View {
    let bot: Bot?
    let doing: LocalizedStringKey

    var body: some View {
        HStack(spacing: 12) {
            if let bot {
                BotAvatar(id: bot.id, name: bot.name, avatar: bot.avatar, color: bot.color, size: 28)
            } else {
                ProgressView().controlSize(.small).frame(width: 28, height: 28)
            }
            Text(doing)
                .font(.system(size: 17))
                .foregroundStyle(Palette.mutedText)
                .lineLimit(2)
                .contentTransition(.opacity)
                .animation(motion(.easeInOut(duration: 0.25)), value: "\(doing)")
                .modifier(Breathing())
        }
        .padding(.horizontal, 4)
        .padding(.vertical, 4)
        .accessibilityElement(children: .combine)
    }
}

/// Fades the words in and out slowly, so a line that waits still shows the bot at work; still under Reduce Motion.
struct Breathing: ViewModifier {
    @State private var dim = false

    func body(content: Content) -> some View {
        content
            .opacity(dim ? 0.45 : 1)
            .onAppear {
                guard !UIAccessibility.isReduceMotionEnabled else { return }
                withAnimation(.easeInOut(duration: 1.1).repeatForever(autoreverses: true)) { dim = true }
            }
    }
}
