import OrbKit
import SwiftUI

/// What the person's bots learned: what they ask about, how much each keeps, and what happened lately to their notes
/// and skills, each change to take back while nothing changed it since. The skills they propose are on their own page,
/// which this leads to.
struct LearnedCards: View {
    let api: Api
    let open: (MainView.Route) -> Void
    @State private var learned: Learned?
    @State private var bots: [String: String] = [:]
    @State private var all = false
    @State private var opened: String?
    @State private var asking: MemoryFlag?
    @State private var answer = ""
    @State private var problem: String?
    @State private var busy = false

    static let first = 6

    /// A change to a note or to a skill, as its line reads.
    struct Line: Identifiable {
        let id: String
        let at: Int64
        let words: String
        /// What opening the line shows below its words: a skill's text, before and after.
        let more: String?
        let hint: String
        let restorable: Bool
        /// The skill it was made to; none for a note.
        let skill: SkillChange?
    }

    var body: some View {
        // A server from before this answer shows none of these cards.
        VStack(alignment: .leading, spacing: 20) {
            if let learned {
                if !learned.flags.isEmpty { questions(learned.flags) }
                if !learned.bots.isEmpty { kept(learned) }
                changes(lines(learned))
            }
            if let problem { SettingsNote(text: problem, failed: true) }
        }
        .disabled(busy)
        .task {
            bots = Dictionary((try? await api.state())?.bots.map { ($0.id, $0.name) } ?? [], uniquingKeysWith: { a, _ in a })
            learned = try? await api.learned()
        }
        .alert(asking?.about ?? "", isPresented: Binding(get: { asking != nil }, set: { if !$0 { asking = nil } }), presenting: asking) { flag in
            TextField(String(localized: "The right answer"), text: $answer)
            Button(String(localized: "Save")) { settle(flag, answer) }
            Button(String(localized: "Not needed"), role: .destructive) { settle(flag, nil) }
            Button(String(localized: "Cancel"), role: .cancel) {}
        } message: { flag in
            Text(flag.noteText ?? flag.seen ?? String(localized: "The answer becomes a note the bot reads from now on."))
        }
    }

    func questions(_ flags: [MemoryFlag]) -> some View {
        PageSection(
            title: String(localized: "Missing knowledge"),
            footer: String(localized: "What your bots needed during a task but could not find in their notes, or saw contradicted. Your answer becomes a note they read from then on.")
        ) {
            ForEach(Array(flags.enumerated()), id: \.element.id) { i, flag in
                if i > 0 { RowDivider() }
                PageRow(label: flag.about, detail: flag.botName, action: {
                    answer = ""
                    asking = flag
                })
            }
        }
    }

    func kept(_ learned: Learned) -> some View {
        PageSection(title: String(localized: "What your bots learned"), footer: String(localized: "A bot's own notes are on its page.")) {
            if !learned.suggestions.isEmpty {
                PageRow(label: String(localized: "Proposed skills"), value: String(learned.suggestions.count), symbol: .sparkles) { open(.discover(.skills)) }
                RowDivider()
            }
            ForEach(Array(learned.bots.enumerated()), id: \.element.bot) { i, bot in
                if i > 0 { RowDivider() }
                PageRow(label: bots[bot.bot] ?? String(localized: "Bot"), value: String(localized: "\(Int(bot.notes)) notes, \(Int(bot.skills)) skills"))
            }
        }
    }

    @ViewBuilder func changes(_ lines: [Line]) -> some View {
        PageSection(
            title: String(localized: "What changed"),
            footer: String(localized: "What happened lately to your notes and your bots' skills. A change can be taken back while nothing changed it since.")
        ) {
            if lines.isEmpty { PageRow(label: String(localized: "Nothing has changed yet.")) }
            let shown = all ? lines : Array(lines.prefix(Self.first))
            ForEach(Array(shown.enumerated()), id: \.element.id) { i, line in
                if i > 0 { RowDivider() }
                row(line)
            }
            if lines.count > Self.first {
                RowDivider()
                PageRow(label: all ? String(localized: "Show fewer") : String(localized: "Show all \(lines.count)")) { all.toggle() }
            }
        }
    }

    func row(_ line: Line) -> some View {
        let isOpen = opened == line.id
        return VStack(alignment: .leading, spacing: 8) {
            Button { opened = isOpen ? nil : line.id } label: {
                VStack(alignment: .leading, spacing: 2) {
                    Text(line.words).font(.system(size: 17)).foregroundStyle(Palette.foreground).lineLimit(isOpen ? nil : 1)
                        .multilineTextAlignment(.leading)
                    Text(line.hint).font(.system(size: 15)).foregroundStyle(Palette.mutedText).multilineTextAlignment(.leading)
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            if isOpen, let more = line.more {
                Text(more).font(.system(size: 15)).foregroundStyle(Palette.foreground)
            }
            if isOpen, line.restorable {
                Button(String(localized: "Take back")) { takeBack(line) }.buttonStyle(GhostButton())
            }
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 10)
        .frame(minHeight: 52)
    }

    /// Both kinds of change, newest first.
    func lines(_ learned: Learned) -> [Line] {
        let notes = learned.noteChanges.map { c in
            let words = switch c.action {
            case "forget": c.before ?? ""
            case "update": "\(c.before ?? "") → \(c.after ?? "")"
            default: c.after ?? ""
            }
            let what = switch c.action {
            case "write": String(localized: "Note written")
            case "update": String(localized: "Note changed")
            default: String(localized: "Note forgotten")
            }
            return Line(id: c.id, at: c.at, words: words, more: nil, hint: hint(what, c.bot, by: c.by, who: nil, c.at), restorable: c.restorable, skill: nil)
        }
        let skills = learned.skillChanges.map { c in
            let (what, words) = switch (c.before, c.after) {
            case (nil, let after): (String(localized: "Skill added"), after ?? "")
            case (let before?, nil): (String(localized: "Skill taken away"), before)
            case (let before?, let after?): (String(localized: "Skill changed"), "\(String(localized: "Before:"))\n\(before)\n\n\(String(localized: "After:"))\n\(after)")
            }
            return Line(id: c.id, at: c.at, words: c.name, more: words, hint: hint(what, c.bot, by: c.by, who: c.who, c.at), restorable: c.restorable, skill: c)
        }
        return Array((notes + skills).sorted { $0.at > $1.at }.prefix(60))
    }

    func hint(_ what: String, _ bot: String?, by: String, who: String?, _ at: Int64) -> String {
        let person: String? = switch by {
        case "person": who ?? String(localized: "you")
        case "review": String(localized: "a chat review")
        case "tidy": String(localized: "the weekly tidy-up")
        case "shared": String(localized: "given to every bot")
        case "outside": String(localized: "changed in the bot's folder")
        default: nil
        }
        let when = DayLine.format.string(from: Date(timeIntervalSince1970: Double(at) / 1000))
        return [what, bot.flatMap { bots[$0] }, person, when].compactMap(\.self).joined(separator: " · ")
    }

    func takeBack(_ line: Line) {
        run {
            if let skill = line.skill {
                try await api.restoreSkillChange(bot: skill.bot, name: skill.name, change: skill.id)
            } else {
                try await api.restoreNoteChange(line.id)
            }
        }
    }

    /// Answers what a bot asked, or puts it aside when `text` is none.
    func settle(_ flag: MemoryFlag, _ text: String?) {
        let text = text?.trimmingCharacters(in: .whitespacesAndNewlines)
        if text?.isEmpty == true { return }
        run {
            if let text { try await api.answerMemoryFlag(flag.id, text) } else { try await api.dismissMemoryFlag(flag.id) }
        }
    }

    func run(_ work: @escaping () async throws -> Void) {
        Task {
            busy = true
            defer { busy = false }
            do {
                try await work()
                learned = try await api.learned()
                problem = nil
            } catch {
                problem = error.localizedDescription
            }
        }
    }
}
