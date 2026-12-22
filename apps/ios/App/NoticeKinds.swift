import OrbKit
import SwiftUI

/// What the person hears of, by kind: for all bots and, as exceptions, for one.
struct NoticeKinds: View {
    let bots: [Bot]
    let api: Api
    let choices: [NoticeChoice]
    let changed: ([NoticeChoice]) -> Void
    @State private var picked: String?
    @State private var problem: String?

    static let kinds: [NoticeKind] = [.question, .approval, .error, .routine, .reply]

    /// The bot whose exceptions are shown; none for all bots. One deleted since is no longer chosen.
    private var bot: String? { picked.flatMap { id in bots.contains { $0.id == id } ? id : nil } }

    var body: some View {
        PageSection(title: String(localized: "What you hear of"), footer: String(localized: "Holds on your phones and your computers. Choose a bot to make an exception for it.")) {
            MenuRow(label: String(localized: "From"), value: bots.first { $0.id == bot }?.name ?? String(localized: "All bots")) {
                MenuChoice(title: String(localized: "All bots"), picked: bot == nil) { picked = nil }
                ForEach(bots, id: \.id) { b in
                    MenuChoice(title: b.name, picked: bot == b.id) { picked = b.id }
                }
            }
            ForEach(Array(Self.kinds.enumerated()), id: \.offset) { _, kind in
                RowDivider()
                ToggleRow(label: words(kind), isOn: Binding(get: { told(kind) }, set: { choose(kind, $0) }))
            }
            if choices.contains(where: { $0.bot != nil && $0.bot == bot }) {
                RowDivider()
                PageRow(label: String(localized: "Make it as all bots"), symbol: .rotateCw) { takeBack() }
            }
        }
        if let problem { ProblemLine(text: problem) }
    }

    /// The bot's own choice, else the one for all, else yes.
    func told(_ kind: NoticeKind) -> Bool {
        let own = bot.flatMap { b in choices.first { $0.kind == kind && $0.bot == b } }
        return (own ?? choices.first { $0.kind == kind && $0.bot == nil })?.on ?? true
    }

    func words(_ kind: NoticeKind) -> String {
        switch kind {
        case .question: String(localized: "Questions")
        case .approval: String(localized: "Approvals")
        case .error: String(localized: "Failed work")
        case .routine: String(localized: "Routines")
        case .reply: String(localized: "Answers")
        case .unknown(let other): other
        }
    }

    func choose(_ kind: NoticeKind, _ on: Bool) {
        send([EditNoticeChoice(kind: kind, bot: bot, on: on)])
    }

    func takeBack() {
        send(choices.filter { $0.bot == bot }.map { EditNoticeChoice(kind: $0.kind, bot: bot) })
    }

    func send(_ edits: [EditNoticeChoice]) {
        Task {
            do {
                for edit in edits { changed(try await api.chooseNotice(edit)) }
                problem = nil
            } catch {
                problem = error.localizedDescription
            }
        }
    }
}
