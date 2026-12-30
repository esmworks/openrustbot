import OrbKit
import SwiftUI

/// The row on a bot's page that leads to what its owner asks of guests' conversations; there once the bot has a paired
/// chat app that guests write in, or something was asked before.
struct ReviewsRow: View {
    let api: Api
    let bot: Bot
    @State private var asked: BotReview?
    @State private var looks: [ConversationReview] = []
    @State private var guests = false
    @State private var open = false

    /// The chat apps where people other than the owner write to a bot.
    private static let apps = ["slack", "discord", "teams"]

    var body: some View {
        // In a stack while there is nothing to show: a view with nothing in it never reads.
        VStack(spacing: 0) {
            if let asked, guests || !(asked.checks ?? []).isEmpty || !(asked.fields ?? []).isEmpty || !looks.isEmpty {
                PageSection {
                    PageRow(label: String(localized: "Conversation reviews"), detail: about(asked)) { open = true }
                }
            }
        }
        .task { await read() }
        .sheet(isPresented: $open, onDismiss: { Task { await read() } }) {
            ReviewsPage(api: api, bot: bot)
        }
    }

    func about(_ asked: BotReview) -> String {
        let names = (asked.checks ?? []).map(\.question) + (asked.fields ?? []).map(\.name)
        return names.isEmpty ? String(localized: "No questions yet.") : names.joined(separator: " · ")
    }

    /// Read quietly: a bot that is someone else's has none to show.
    func read() async {
        guard let read = try? await api.review(bot: bot.id) else { return }
        looks = (try? await api.conversationReviews(bot: bot.id)) ?? looks
        if !guests {
            for app in Self.apps where (try? await api.chatApp(bot: bot.id, kind: app))??.paired != nil { guests = true }
        }
        asked = read
    }
}

/// Yes/no questions a small model answers about each conversation a guest has with the bot, pieces of information it
/// takes out, and its latest looks. A change is saved at once.
struct ReviewsPage: View {
    let api: Api
    let bot: Bot
    @State private var asked: BotReview?
    @State private var looks: [ConversationReview] = []
    @State private var question = ""
    @State private var field = ""
    @State private var all = false
    @State private var busy = false
    @State private var shown: URL?
    @State private var problem: String?
    @Environment(\.dismiss) private var dismiss

    private static let first = 6

    var body: some View {
        NavigationStack {
            Page(title: String(localized: "Conversation reviews")) {
                PageHint(String(localized: "When a guest's conversation with this bot on Slack, Discord or Teams goes quiet for 30 minutes, a small model answers your questions about it and takes out the information you name. Nothing is published."))
                if let problem { ProblemLine(text: problem, comes: true) }
                if let asked {
                    SwiftUI.Group {
                        questions(asked)
                        fields(asked)
                    }
                    .disabled(busy)
                    if !looks.isEmpty { latest }
                } else if problem == nil {
                    ProgressView().frame(maxWidth: .infinity, minHeight: 120)
                }
            }
            .toolbar { ToolbarItem(placement: .confirmationAction) { Button("Done") { dismiss() } } }
        }
        .filePreview($shown)
        .task {
            do {
                asked = try await api.review(bot: bot.id)
                looks = try await api.conversationReviews(bot: bot.id)
            } catch { problem = error.localizedDescription }
        }
    }

    func questions(_ asked: BotReview) -> some View {
        let checks = asked.checks ?? []
        return PageSection(title: String(localized: "Yes/no questions"),
                           footer: String(localized: "Each look answers them. Turn on “Tell me” to be notified when the answer is yes.")) {
            if checks.isEmpty { PageRow(label: String(localized: "No questions yet.")) }
            ForEach(Array(checks.enumerated()), id: \.offset) { i, check in
                if i > 0 { RowDivider() }
                VStack(alignment: .leading, spacing: 0) {
                    line(check.question) { save { $0.checks?.remove(at: i) } }
                    ToggleRow(label: String(localized: "Tell me"), isOn: Binding { check.notify == true } set: { on in save { $0.checks?[i].notify = on } })
                }
            }
            RowDivider()
            adding(String(localized: "Did they ask for a refund?"), $question) { words in
                save { $0.checks = ($0.checks ?? []) + [ReviewCheck(id: "", question: words, notify: false)] }
            }
        }
    }

    func fields(_ asked: BotReview) -> some View {
        let fields = asked.fields ?? []
        return PageSection(title: String(localized: "Information to take out"),
                           footer: String(localized: "The value the conversation states, or empty when it does not.")) {
            if fields.isEmpty { PageRow(label: String(localized: "No fields yet.")) }
            ForEach(Array(fields.enumerated()), id: \.offset) { i, one in
                if i > 0 { RowDivider() }
                line(one.name) { save { $0.fields?.remove(at: i) } }
            }
            RowDivider()
            adding(String(localized: "Order number"), $field) { words in
                save { $0.fields = ($0.fields ?? []) + [ReviewField(id: "", name: words, hint: "")] }
            }
        }
    }

    func line(_ words: String, remove: @escaping () -> Void) -> some View {
        HStack(spacing: 12) {
            Text(verbatim: words).font(.system(size: 17)).foregroundStyle(Palette.foreground)
            Spacer(minLength: 8)
            Button("Remove", action: remove).font(.system(size: 16)).foregroundStyle(Palette.mutedText)
        }
        .padding(.horizontal, 16).padding(.vertical, 10).frame(minHeight: 52)
    }

    func adding(_ prompt: String, _ text: Binding<String>, add: @escaping (String) -> Void) -> some View {
        let done = {
            let words = text.wrappedValue.typed
            guard !words.isEmpty, !busy else { return }
            text.wrappedValue = ""
            add(words)
        }
        return HStack(spacing: 12) {
            TextField(prompt, text: text).font(.system(size: 17)).onSubmit(done)
            Button("Add", action: done).disabled(text.wrappedValue.typed.isEmpty)
        }
        .padding(.horizontal, 16).frame(minHeight: 52)
    }

    var latest: some View {
        PageSection(title: String(localized: "Latest looks")) {
            ForEach(Array((all ? looks : Array(looks.prefix(Self.first))).enumerated()), id: \.element.id) { i, look in
                if i > 0 { RowDivider() }
                HStack(alignment: .top, spacing: 12) {
                    // A look that told the owner is marked where the eye starts the row.
                    Circle().fill(look.flagged ? Palette.brand : Palette.border).frame(width: 8, height: 8).padding(.top, 7)
                    VStack(alignment: .leading, spacing: 4) {
                        Text(verbatim: [look.guest ?? "", RoutineRunsSection.time(look.throughAt)].filter { !$0.isEmpty }.joined(separator: " · "))
                            .font(.system(size: 15)).foregroundStyle(Palette.mutedText)
                        ForEach(Array(Self.lines(look).enumerated()), id: \.offset) { _, line in
                            Text(verbatim: line).font(.system(size: 16)).foregroundStyle(Palette.foreground)
                        }
                    }
                    Spacer(minLength: 0)
                }
                .padding(.horizontal, 16).padding(.vertical, 10)
            }
            if !all, looks.count > Self.first {
                RowDivider()
                PageRow(label: String(localized: "Show all (\(looks.count))")) { all = true }
            }
            RowDivider()
            PageRow(label: String(localized: "Download CSV"), symbol: .download) { export() }
        }
    }

    static func lines(_ look: ConversationReview) -> [String] {
        look.checks.map { "\($0.question): \(answer($0.answer))" } + look.fields.filter { !$0.value.isEmpty }.map { "\($0.name): \($0.value)" }
    }

    static func answer(_ word: String) -> String {
        switch word {
        case "yes": String(localized: "review.yes", defaultValue: "yes")
        case "no": String(localized: "review.no", defaultValue: "no")
        default: String(localized: "review.unclear", defaultValue: "unclear")
        }
    }

    func save(_ change: (inout BotReview) -> Void) {
        guard var next = asked else { return }
        let before = next
        change(&next)
        asked = next
        busy = true
        Task {
            defer { busy = false }
            do {
                asked = try await api.setReview(bot: bot.id, next)
                problem = nil
            } catch {
                // A change the server did not take is taken back on the screen.
                asked = before
                problem = error.localizedDescription
            }
        }
    }

    func export() {
        attempt { problem = $0 } _: {
            shown = try shownFile(try await api.conversationReviewsCsv(bot: bot.id), name: String(localized: "\(bot.name) conversation reviews") + ".csv")
        }
    }
}
