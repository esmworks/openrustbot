import OrbKit
import SwiftUI

/// The notes bots go by, the person's own or one bot's. Bots write long notes and many of them, so each is short until
/// it is pressed, the newest few show until all are asked for, and a search finds one by its words.
struct NotesSection: View {
    let api: Api
    /// Whose notes; none for what every bot knows of the person.
    let bot: String?
    let title: String
    let footer: String
    let none: String
    /// Opens the chat a note was learned in.
    var openSource: ((NoteSource) -> Void)?
    @State private var notes: Notes?
    @State private var find = ""
    @State private var all = false
    @State private var opened: String?
    @State private var writing = ""
    @State private var problem: String?

    /// How many show until all are asked for; with no more than these there is nothing to search either.
    private static let first = 6

    var found: [Note] {
        let typed = find.trimmingCharacters(in: .whitespaces)
        let list = notes?.notes ?? []
        if !typed.isEmpty { return list.filter { holds($0.text, typed: typed) } }
        return all ? list : Array(list.prefix(Self.first))
    }

    var hint: String {
        // How full the pinned notes are matters once there are some.
        guard let notes, notes.essentialBytes > 0 else { return footer }
        return footer + "\n" + String(localized: "Pinned notes are always given to the bot in every conversation (\(notes.essentialBytes.formatted()) / \(notes.essentialBudget.formatted()) bytes used); the bot finds the others when it searches.")
    }

    var body: some View {
        let many = (notes?.notes.count ?? 0) > Self.first
        PageSection(title: title, footer: hint) {
            if many {
                TextField(String(localized: "Search notes"), text: $find).font(.system(size: 17)).padding(16)
                RowDivider()
            }
            if let notes, notes.notes.isEmpty {
                PageRow(label: none)
            } else if notes == nil, problem == nil {
                PageRow(label: String(localized: "Loading…"))
            } else if notes != nil, found.isEmpty {
                PageRow(label: String(localized: "No note matches."))
            }
            ForEach(Array(found.enumerated()), id: \.element.id) { i, note in
                if i > 0 { RowDivider() }
                row(note)
            }
            if many, find.trimmingCharacters(in: .whitespaces).isEmpty {
                RowDivider()
                // Not a row that leads to another page: the rest opens in place.
                Button { all.toggle() } label: {
                    Text(all ? String(localized: "Show less") : String(localized: "Show all (\(notes?.notes.count ?? 0))"))
                        .font(.system(size: 17)).foregroundStyle(Palette.mutedText)
                        .frame(maxWidth: .infinity, minHeight: 52).contentShape(Rectangle())
                }
                .buttonStyle(Pressed(shape: Rectangle()))
            }
            if bot == nil {
                RowDivider()
                HStack(alignment: .bottom, spacing: 8) {
                    TextField(String(localized: "Add something the bots should know about you"), text: $writing, axis: .vertical)
                        .lineLimit(1...6).font(.system(size: 17))
                    Button(String(localized: "Add")) { add() }
                        .disabled(writing.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                }
                .padding(16)
            }
            if let problem {
                RowDivider()
                ProblemLine(text: problem).padding(.vertical, 10)
            }
        }
        .task { await load() }
    }

    @ViewBuilder func row(_ note: Note) -> some View {
        let open = opened == note.id
        VStack(alignment: .leading, spacing: 10) {
            Button { opened = open ? nil : note.id } label: {
                HStack(alignment: .top, spacing: 12) {
                    (note.essential ? Glyph.pin : .stickyNote).image(22).frame(width: 24)
                    VStack(alignment: .leading, spacing: 2) {
                        Text(verbatim: note.text).font(.system(size: 17)).lineLimit(open ? nil : 2).multilineTextAlignment(.leading)
                        Text(verbatim: origin(note)).font(.system(size: 14)).foregroundStyle(Palette.mutedText)
                    }
                    Spacer(minLength: 0)
                }
                .foregroundStyle(Palette.foreground)
                .contentShape(Rectangle())
            }
            .buttonStyle(.plain)
            if open {
                HStack(spacing: 8) {
                    Button(note.essential ? String(localized: "Unpin") : String(localized: "Pin")) { pin(note) }
                    if let source = note.source, let openSource {
                        Button(String(localized: "Open its chat")) { openSource(source) }
                    }
                    Button(String(localized: "Forget")) { forget(note) }
                }
                .buttonStyle(SoftButton())
                .padding(.leading, 36)
            }
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 12)
        .swipeToDelete(String(localized: "Forget")) { forget(note) }
    }

    /// Who wrote it, whether it ran out, and when a bot learned it.
    func origin(_ note: Note) -> String {
        var said = [note.origin == "bot" ? String(localized: "Written by the bot") : String(localized: "Written by you")]
        // The server still lists a note that has run out, which it no longer gives or finds.
        if let end = note.expiresAt, Double(end) / 1000 <= Date.now.timeIntervalSince1970 { said.append(String(localized: "ended, no longer given or found")) }
        if let source = note.source {
            said.append(String(localized: "learned on \(Date(timeIntervalSince1970: Double(source.at) / 1000).formatted(date: .abbreviated, time: .omitted))"))
        }
        return said.joined(separator: " · ")
    }

    func load() async {
        do {
            notes = try await api.notes(bot: bot)
            problem = nil
        } catch {
            if !Task.isCancelled { problem = error.localizedDescription }
        }
    }

    func change(_ work: @escaping @MainActor () async throws -> Void) {
        attempt({ problem = $0 }) {
            try await work()
            // Read again for the room the pinned ones take.
            notes = try await api.notes(bot: bot)
        }
    }

    func add() {
        let text = writing.trimmingCharacters(in: .whitespacesAndNewlines)
        change {
            _ = try await api.newNote(bot: bot, NewNote(text: text))
            writing = ""
        }
    }

    func pin(_ note: Note) { change { _ = try await api.editNote(note.id, EditNote(essential: !note.essential)) } }

    func forget(_ note: Note) { change { try await api.forgetNote(note.id) } }
}
