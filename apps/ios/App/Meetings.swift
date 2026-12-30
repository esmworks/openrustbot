import OrbKit
import SwiftUI
import UniformTypeIdentifiers

/// The meetings the person gave a transcript of, and the minutes a bot wrote of each.
struct MeetingsView: View {
    let store: ChatStore
    let api: Api
    let me: Person?
    /// Opens a meeting's page.
    let open: (String) -> Void

    /// None until they are read.
    @State private var meetings: [Meeting]?
    @State private var making = false
    @State private var problem: String?
    @State private var typed = ""
    /// More than this many get a field to look through them.
    private let many = 8

    var writing: Bool { (meetings ?? []).contains { $0.status == .writing } }

    var body: some View {
        Page(title: String(localized: "Meetings")) {
            if let problem { ProblemLine(text: problem) }
            if let meetings {
                if meetings.isEmpty {
                    PageSection(footer: String(localized: "Paste a meeting's transcript or read it from a .txt, .vtt or .srt file; the bot writes the minutes: a summary, decisions and action items.")) {
                        PageRow(label: String(localized: "No meetings yet."))
                        RowDivider()
                        PageRow(label: String(localized: "New meeting"), symbol: .plus) { making = true }
                    }
                } else {
                    if meetings.count > many { SearchField(text: $typed, prompt: String(localized: "Search")) }
                    let shown = found(meetings)
                    PageSection {
                        if shown.isEmpty { PageRow(label: String(localized: "Nothing found.")) }
                        ForEach(Array(shown.enumerated()), id: \.element.id) { i, meeting in
                            if i > 0 { RowDivider() }
                            PageRow(label: meeting.title, detail: detail(meeting), symbol: meeting.status == .failed ? .triangleAlert : nil) {
                                open(meeting.id)
                            }
                        }
                    }
                }
            } else if problem == nil {
                Text("Loading…").font(.system(size: 15)).foregroundStyle(Palette.mutedText)
            }
        }
        .toolbar {
            ToolbarItem(placement: .topBarTrailing) {
                IconButton(symbol: .plus, label: "New meeting") { making = true }
            }
        }
        .refreshable { await load() }
        // Read again while minutes are being written, and no longer.
        .task(id: writing) {
            await load()
            while writing, !Task.isCancelled {
                try? await Task.sleep(for: .seconds(2))
                if Task.isCancelled { return }
                await load()
            }
        }
        .sheet(isPresented: $making) {
            MeetingForm(store: store, api: api, me: me) { made in
                meetings = [made] + (meetings ?? [])
                open(made.id)
            }
        }
    }

    func found(_ all: [Meeting]) -> [Meeting] {
        guard let words = typed.typedOrNone else { return all }
        return all.filter { $0.title.localizedStandardContains(words) || ($0.minutes?.summary ?? "").localizedStandardContains(words) }
    }

    func detail(_ m: Meeting) -> String {
        var line = [MeetingPage.time(m.heldAt)]
        switch m.status {
        case .writing: line.append(String(localized: "Writing the minutes…"))
        case .failed: line.append(String(localized: "Minutes could not be written"))
        case .ready, .unknown: break
        }
        if let count = m.minutes?.actions?.count, count > 0 { line.append(String(localized: "\(count) actions")) }
        let summary = m.minutes?.summary ?? ""
        return line.joined(separator: " · ") + (summary.isEmpty ? "" : "\n" + summary)
    }

    func load() async {
        do {
            meetings = try await api.meetings()
            problem = nil
        } catch { if !Task.isCancelled { problem = error.localizedDescription } }
    }
}

/// One meeting: what was decided, what is to be done, with each item one tap from the board, and the transcript.
struct MeetingPage: View {
    let store: ChatStore
    let api: Api
    let id: String
    let openChat: (String) -> Void
    let deleted: () -> Void

    @State private var meeting: Meeting?
    @State private var busy = false
    @State private var whole = false
    @State private var problem: String?
    @State private var ask: Ask?
    /// As much of a transcript as the page draws at once; an hour of talk slows a phone down.
    private let most = 6_000

    static func time(_ ms: Int64) -> String {
        Date(timeIntervalSince1970: TimeInterval(ms) / 1000).formatted(date: .abbreviated, time: .shortened)
    }

    var body: some View {
        Page(title: meeting?.title ?? String(localized: "Meetings")) {
            if let problem { ProblemLine(text: problem, comes: true) }
            if let meeting {
                PageSection {
                    PageRow(label: meeting.title, detail: about(meeting))
                    if meeting.status == .writing {
                        PageHint(String(localized: "Writing the minutes… They will show up here when done."))
                    }
                }
                if meeting.status == .failed {
                    ProblemLine(text: String(localized: "Minutes could not be written: \(meeting.error ?? "")"))
                    PageSection { PageRow(label: String(localized: "Try again"), symbol: .rotateCw) { act { try await api.rewriteMinutes(id) } } }
                }
                if let minutes = meeting.minutes {
                    if !minutes.summary.isEmpty {
                        PageSection(title: String(localized: "Summary")) { said(minutes.summary) }
                    }
                    lines(String(localized: "Decisions"), minutes.decisions ?? [])
                    actions(minutes.actions ?? [])
                    lines(String(localized: "Open questions"), minutes.questions ?? [])
                }
                transcript(meeting)
                PageSection {
                    if meeting.status == .ready {
                        PageRow(label: String(localized: "Have the minutes rewritten"), symbol: .rotateCw) { act { try await api.rewriteMinutes(id) } }
                        RowDivider()
                    }
                    if let chat = meeting.chat {
                        PageRow(label: String(localized: "Open the chat it was written in"), symbol: .messageCircle) { openChat(chat) }
                        RowDivider()
                    }
                    PageRow(label: String(localized: "Delete meeting"), symbol: .trash, destructive: true) {
                        ask = Ask(title: String(localized: "Delete meeting"),
                                  words: String(localized: "Delete the meeting \"\(meeting.title)\", its minutes and its transcript? Items already turned into tasks stay on the board."),
                                  yes: String(localized: "Delete")) {
                            try await api.deleteMeeting(id)
                            deleted()
                        }
                    }
                }
            } else if problem == nil {
                Text("Loading…").font(.system(size: 15)).foregroundStyle(Palette.mutedText)
            }
        }
        .disabled(busy)
        .asks($ask) { problem = $0 }
        .task(id: meeting?.status == .writing) {
            await load()
            while meeting?.status == .writing, !Task.isCancelled {
                try? await Task.sleep(for: .seconds(2))
                if Task.isCancelled { return }
                await load()
            }
        }
    }

    func about(_ m: Meeting) -> String {
        let bot = m.bot.flatMap { b in store.bots.first { $0.id == b }?.name }
        return ([Self.time(m.heldAt)] + (bot.map { [String(localized: "· written by \($0)")] } ?? [])).joined(separator: " ")
    }

    func said(_ words: String) -> some View {
        Text(words).font(.system(size: 17)).foregroundStyle(Palette.foreground).textSelection(.enabled)
            .frame(maxWidth: .infinity, alignment: .leading).padding(16)
    }

    func lines(_ title: String, _ items: [String]) -> some View {
        PageSection(title: title) {
            if items.isEmpty { PageRow(label: String(localized: "None.")) }
            ForEach(Array(items.enumerated()), id: \.offset) { i, item in
                if i > 0 { RowDivider() }
                said(item)
            }
        }
    }

    func actions(_ items: [ActionItem]) -> some View {
        PageSection(title: String(localized: "Action items")) {
            if items.isEmpty { PageRow(label: String(localized: "None.")) }
            ForEach(Array(items.enumerated()), id: \.offset) { i, item in
                if i > 0 { RowDivider() }
                VStack(alignment: .leading, spacing: 4) {
                    Text(item.text).font(.system(size: 17)).foregroundStyle(Palette.foreground).textSelection(.enabled)
                    if let who = who(item) { Text(who).font(.system(size: 15)).foregroundStyle(Palette.mutedText) }
                    if let n = item.taskNumber, item.task != nil {
                        Text("Task #\(Int(n))").font(.system(size: 15)).foregroundStyle(Palette.mutedText)
                    } else {
                        Button { act { try await api.meetingTasks(id, actions: [UInt32(i)]) } } label: {
                            Text("Make a task").font(.system(size: 15, weight: .medium)).foregroundStyle(Palette.foreground)
                                .frame(minHeight: 44).contentShape(Rectangle())
                        }
                        .buttonStyle(.plain)
                    }
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(.horizontal, 16)
                .padding(.top, 14)
                .padding(.bottom, item.task == nil ? 2 : 14)
            }
            if items.count > 1, items.contains(where: { $0.task == nil }) {
                RowDivider()
                PageRow(label: String(localized: "Make tasks of all"), symbol: .listTodo) { act { try await api.meetingTasks(id) } }
            }
        }
    }

    func who(_ item: ActionItem) -> String? {
        let parts = [item.owner ?? "", item.due.map { String(localized: "due \(dayWords($0))") } ?? ""].filter { !$0.isEmpty }
        return parts.isEmpty ? nil : parts.joined(separator: " · ")
    }

    @ViewBuilder func transcript(_ m: Meeting) -> some View {
        if let words = m.transcript, !words.isEmpty {
            PageSection(title: String(localized: "Transcript")) {
                PageRow(label: whole ? String(localized: "Hide the transcript") : String(localized: "Show the transcript"), symbol: .scrollText) { whole.toggle() }
                if whole {
                    RowDivider()
                    said(words.count > most ? String(localized: "\(String(words.prefix(most)))\n… (the rest is not shown here; the bot read all of it)") : words)
                }
            }
        }
    }

    func load() async {
        do { meeting = try await api.meeting(id) } catch { if !Task.isCancelled { problem = error.localizedDescription } }
    }

    func act(_ work: @escaping @MainActor () async throws -> Meeting) {
        busy = true
        problem = nil
        Task {
            defer { busy = false }
            do {
                var now = try await work()
                // Some answers leave the transcript out; the one on the page stays.
                if now.transcript == nil { now.transcript = meeting?.transcript }
                meeting = now
            } catch { problem = error.localizedDescription }
        }
    }
}

/// A transcript to have minutes written of: pasted, or read from a file.
struct MeetingForm: View {
    let store: ChatStore
    let api: Api
    let me: Person?
    let made: (Meeting) -> Void

    @Environment(\.dismiss) private var dismiss
    @State private var title = ""
    @State private var held = Date()
    @State private var bot: String?
    @State private var transcript = ""
    @State private var file: (name: String, words: String)?
    @State private var picking = false
    @State private var busy = false
    @State private var problem: String?
    /// A transcript is never this big; reading a film picked by mistake would fill the phone's memory.
    private nonisolated static let fileMax = 4 * 1024 * 1024

    var bots: [Bot] { store.bots.filter { $0.archived != true && $0.paused != true && ($0.owner == nil || $0.owner == me?.id) } }
    var words: String { file?.words ?? transcript }

    var body: some View {
        NavigationStack {
            Page(title: String(localized: "New meeting")) {
                if let problem { ProblemLine(text: problem, comes: true) }
                PageSection {
                    TextRow(title: String(localized: "Title"), text: $title)
                    RowDivider()
                    DatePicker(selection: $held) { Text("When").font(.system(size: 17)).foregroundStyle(Palette.foreground) }
                        .padding(.horizontal, 16).padding(.vertical, 8)
                    RowDivider()
                    MenuRow(label: String(localized: "Bot that writes the minutes"), value: name) {
                        MenuChoice(title: String(localized: "First suitable bot"), picked: bot == nil) { bot = nil }
                        ForEach(bots, id: \.id) { b in MenuChoice(title: b.name, picked: bot == b.id) { bot = b.id } }
                    }
                }
                PageSection(title: String(localized: "Transcript"), footer: String(localized: "Pasted text or a .txt, .vtt or .srt file. Recording audio is not available yet.")) {
                    if let file {
                        PageRow(label: file.name, value: Int64(file.words.utf8.count).formatted(.byteCount(style: .file)), symbol: .file)
                        RowDivider()
                        PageRow(label: String(localized: "Remove"), symbol: .x, destructive: true) { self.file = nil }
                    } else {
                        TextBlock(title: String(localized: "Paste the conversation here"), text: $transcript)
                        RowDivider()
                        PageRow(label: String(localized: "Read from a file"), symbol: .file) { picking = true }
                    }
                }
                Button { Task { await write() } } label: {
                    Text(busy ? "Sending…" : "Write the minutes").frame(maxWidth: .infinity)
                }
                .buttonStyle(PrimaryButton())
                .disabled(busy)
            }
            .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } } }
        }
        // What was pasted is not lost to a stray pull.
        .interactiveDismissDisabled(busy || !words.isEmpty)
        .fileImporter(isPresented: $picking, allowedContentTypes: [.text, .data]) { result in
            switch result {
            case .success(let url): Task { await read(url) }
            case .failure(let why): problem = why.localizedDescription
            }
        }
    }

    var name: String { bot.flatMap { b in bots.first { $0.id == b }?.name } ?? String(localized: "First suitable bot") }

    func read(_ url: URL) async {
        problem = nil
        do {
            let data = try await Task.detached {
                // A file outside the app is readable only between these two calls.
                let opened = url.startAccessingSecurityScopedResource()
                defer { if opened { url.stopAccessingSecurityScopedResource() } }
                let size = try url.resourceValues(forKeys: [.fileSizeKey]).fileSize ?? 0
                return size > Self.fileMax ? nil : try Data(contentsOf: url)
            }.value
            guard let data else { return problem = String(localized: "The file is over 4 MB; a transcript is never this big.") }
            file = (url.lastPathComponent, String(decoding: data, as: UTF8.self))
            if title.typed.isEmpty { title = url.deletingPathExtension().lastPathComponent }
        } catch {
            problem = String(localized: "Could not read the file: \(error.localizedDescription)")
        }
    }

    func write() async {
        guard let title = title.typedOrNone else { return problem = String(localized: "Write the meeting's title.") }
        guard words.typedOrNone != nil else { return problem = String(localized: "Write the meeting's transcript or read it from a file.") }
        busy = true
        problem = nil
        defer { busy = false }
        do {
            let meeting = try await api.newMeeting(NewMeeting(title: title, heldAt: Int64(held.timeIntervalSince1970 * 1000), bot: bot, transcript: words))
            dismiss()
            made(meeting)
        } catch { problem = error.localizedDescription }
    }
}
