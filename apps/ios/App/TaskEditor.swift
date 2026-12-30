import OrbKit
import SwiftUI

/// A task to read and change, or a new one to write: title, description, status, priority, bot and labels, then its
/// comments and its chat.
struct TaskEditor: View {
    let store: ChatStore
    let api: Api
    /// The board's task being edited; none for a new one.
    let taskId: String?
    let openChat: (String) -> Void
    let changed: (BoardTask) -> Void
    let removed: (String) -> Void

    @Environment(\.dismiss) private var dismiss
    @State private var title = ""
    @State private var text = ""
    @State private var status = TaskStatus.todo
    @State private var priority = TaskPriority.normal
    @State private var bot: String?
    @State private var labels: [String] = []
    @State private var newLabel = ""
    /// The task it is part of, and the ones it waits for, by id.
    @State private var parent: String?
    @State private var needs: [String] = []
    @State private var picking: TaskLink?
    @State private var newPart = ""
    @State private var comment = ""
    @State private var busy = false
    @State private var error: String?
    @State private var asking = false
    @State private var started = false

    /// The task as the board has it now, so a comment or a move the bot made shows without closing the sheet.
    var task: BoardTask? { taskId.flatMap { id in store.tasks.first { $0.id == id } } }

    var body: some View {
        NavigationStack {
            Page(title: task.map { "#\($0.number)" } ?? String(localized: "New task")) {
                fields
                if let task {
                    TaskParts(store: store, task: task, title: $newPart, busy: busy) { Task { await addPart(to: task) } }
                    work(task)
                    comments(task)
                    PageSection {
                        PageRow(label: String(localized: "Delete"), symbol: .trash, destructive: true) { asking = true }
                    }
                } else {
                    Text("If you give it to a bot, the bot starts working on it right away; its reply comes back as a comment on the task.")
                        .font(.system(size: 15)).foregroundStyle(Palette.mutedText).padding(.horizontal, 16)
                }
                if let error {
                    Text(error).font(.system(size: 15)).foregroundStyle(Palette.destructive).padding(.horizontal, 16)
                }
            }
            .toolbar {
                ToolbarItem(placement: .topBarLeading) { Button("Close") { dismiss() } }
                ToolbarItem(placement: .topBarTrailing) {
                    Button(task == nil ? String(localized: "Create") : String(localized: "Save")) { Task { await save() } }
                        .disabled(busy || title.trimmingCharacters(in: .whitespaces).isEmpty)
                }
            }
        }
        .onAppear(perform: fill)
        .sheet(item: $picking) { link in
            TaskPicker(tasks: store.tasks.linkable(from: taskId, chosen: needs, link: link)) { id in
                switch link {
                case .partOf: parent = id
                case .waitsFor: needs.append(id)
                }
            }
        }
        .confirmationDialog(String(localized: "Delete task"), isPresented: $asking, titleVisibility: .visible) {
            Button("Delete", role: .destructive) { Task { await delete() } }
            Button("Cancel", role: .cancel) {}
        } message: {
            if let task {
                if task.chat != nil {
                    Text("Delete the task \"#\(Int(task.number)) \(task.title)\" together with its comments and the chat the bot worked on it in?")
                } else {
                    Text("Delete the task \"#\(Int(task.number)) \(task.title)\" together with its comments?")
                }
            }
        }
    }

    /// The fields start from the task once; after that they hold what the person typed, whatever the feed brings.
    func fill() {
        guard !started else { return }
        started = true
        guard let task else { return }
        title = task.title
        text = task.description ?? ""
        status = task.status
        priority = task.priority
        bot = task.bot
        labels = task.labels ?? []
        parent = task.parent
        needs = task.needs ?? []
    }

    // MARK: Fields

    var fields: some View {
        VStack(alignment: .leading, spacing: 20) {
            PageSection(title: String(localized: "Title")) {
                TextField(String(localized: "Prepare the weekly report"), text: $title, axis: .vertical)
                    .font(.system(size: 17)).padding(16)
            }
            PageSection(title: String(localized: "Description")) {
                TextField(String(localized: "What is to be done, and when it counts as finished"), text: $text, axis: .vertical)
                    .lineLimit(3...12).font(.system(size: 17)).padding(16)
            }
            PageSection {
                if task != nil {
                    choice(String(localized: "Status"), value: status.title, options: TaskStatus.choices.map { s in Option(title: s.title, on: s == status) { status = s } })
                    RowDivider()
                }
                choice(String(localized: "Priority"), value: priority.title, options: TaskPriority.choices.map { p in Option(title: p.title, on: p == priority) { priority = p } })
                RowDivider()
                choice(String(localized: "Bot"), value: store.bots.first { $0.id == bot }?.name ?? String(localized: "No bot"),
                       options: noBot + store.bots.map { b in Option(title: b.name, on: b.id == bot) { bot = b.id } })
            }
            labelsSection
            linksSection
        }
    }

    /// The task it is part of and the ones it waits for, each with a cross, and a row that opens the picker.
    var linksSection: some View {
        PageSection(footer: needs.isEmpty ? nil : String(localized: "The bot starts on it by itself once the tasks it waits for are done.")) {
            if let task = store.tasks.first(where: { $0.id == parent }) {
                linked(task, under: String(localized: "Part of")) { parent = nil }
            } else {
                PageRow(label: String(localized: "Part of…"), symbol: .plus) { picking = .partOf }
            }
            RowDivider()
            ForEach(needs, id: \.self) { id in
                if let task = store.tasks.first(where: { $0.id == id }) {
                    linked(task, under: String(localized: "Waits for")) { needs.removeAll { $0 == id } }
                    RowDivider()
                }
            }
            PageRow(label: String(localized: "Waits for…"), symbol: .plus) { picking = .waitsFor }
        }
    }

    func linked(_ task: BoardTask, under what: String, remove: @escaping () -> Void) -> some View {
        HStack(spacing: 8) {
            VStack(alignment: .leading, spacing: 2) {
                Text(what).font(.system(size: 13)).foregroundStyle(Palette.mutedText)
                TaskLine(task: task)
            }
            Spacer(minLength: 0)
            Button(action: remove) { Glyph.x.image().foregroundStyle(Palette.mutedText).frame(width: 44, height: 44) }
                .accessibilityLabel(Text("Remove the link to #\(Int(task.number)) \(task.title)"))
        }
        .padding(.leading, 16).padding(.vertical, 8)
    }

    /// One choice of a menu row.
    struct Option {
        let title: String
        let on: Bool
        let pick: () -> Void
    }

    var noBot: [Option] { [Option(title: String(localized: "No bot"), on: bot == nil) { bot = nil }] }

    /// A row that opens a menu of its choices, the check on the current one.
    func choice(_ label: String, value: String, options: [Option]) -> some View {
        Menu {
            ForEach(Array(options.enumerated()), id: \.offset) { _, o in
                Button { o.pick() } label: {
                    if o.on { Label(o.title, glyph: .check) } else { Text(o.title) }
                }
            }
        } label: {
            HStack(spacing: 12) {
                Text(label).font(.system(size: 17)).foregroundStyle(Palette.foreground)
                Spacer(minLength: 8)
                Text(value).font(.system(size: 17)).foregroundStyle(Palette.mutedText).lineLimit(1)
                Glyph.chevronsUpDown.image(16).foregroundStyle(Palette.mutedText)
            }
            .padding(.horizontal, 16)
            .frame(minHeight: 52)
            .contentShape(Rectangle())
        }
    }

    var labelsSection: some View {
        PageSection(title: String(localized: "Labels")) {
            ForEach(labels, id: \.self) { label in
                HStack {
                    Text(label).font(.system(size: 17)).foregroundStyle(Palette.foreground)
                    Spacer()
                    Button { labels.removeAll { $0 == label } } label: {
                        Glyph.x.image().foregroundStyle(Palette.mutedText).frame(width: 44, height: 44)
                    }
                    .accessibilityLabel(Text("Remove the label \(label)"))
                }
                .padding(.leading, 16)
                .frame(minHeight: 44)
                RowDivider()
            }
            TextField(String(localized: "Add a label"), text: $newLabel)
                .font(.system(size: 17)).padding(16)
                .submitLabel(.done)
                .onSubmit(addLabel)
        }
    }

    func addLabel() {
        let label = newLabel.trimmingCharacters(in: .whitespaces)
        if !label.isEmpty && !labels.contains(label) { labels.append(label) }
        newLabel = ""
    }

    // MARK: The task's work and talk

    @ViewBuilder
    func work(_ task: BoardTask) -> some View {
        if let chat = task.chat {
            let running = store.chats.first { $0.id == chat }?.runningTurn != nil
            PageSection(footer: String(localized: "Moving it to In progress, or writing a comment, starts the bot on it again.")) {
                PageRow(label: running ? String(localized: "Bot is working · open the chat") : String(localized: "Open chat"), symbol: .messageCircle) {
                    openChat(chat)
                }
            }
        }
    }

    func comments(_ task: BoardTask) -> some View {
        let list = task.comments ?? []
        return PageSection(title: String(localized: "Activity")) {
            Text(verbatim: (task.createdByBot == nil ? String(localized: "You opened the task") : String(localized: "\(writer(task.createdByBot)) opened the task")) + " · " + shortTime(task.createdAt)).font(.system(size: 15)).foregroundStyle(Palette.mutedText)
                .frame(maxWidth: .infinity, alignment: .leading).padding(16)
            RowDivider()
            ForEach(list, id: \.id) { c in
                VStack(alignment: .leading, spacing: 4) {
                    HStack {
                        Text(writer(c.bot))
                            .font(.system(size: 15, weight: .semibold)).foregroundStyle(Palette.foreground)
                        Text(shortTime(c.createdAt)).font(.system(size: 13)).foregroundStyle(Palette.mutedText)
                    }
                    Text(c.text).font(.system(size: 16)).foregroundStyle(Palette.foreground).textSelection(.enabled)
                }
                .frame(maxWidth: .infinity, alignment: .leading)
                .padding(16)
                RowDivider()
            }
            HStack(alignment: .bottom, spacing: 8) {
                TextField(task.bot == nil ? String(localized: "Write a comment") : String(localized: "Write a comment; the bot goes back to the task"), text: $comment, axis: .vertical)
                    .lineLimit(1...6).font(.system(size: 17))
                Button { Task { await send() } } label: {
                    Glyph.arrowUp.image(36)
                        .foregroundStyle(comment.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty ? Palette.outline : Palette.primary)
                }
                .disabled(busy || comment.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty)
                .accessibilityLabel(Text("Send"))
            }
            .padding(12)
        }
    }

    /// Who opened the task or wrote a comment; none is the person.
    func writer(_ bot: String?) -> String {
        guard let bot else { return String(localized: "You") }
        return store.bots.first { $0.id == bot }?.name ?? String(localized: "Deleted bot")
    }

    // MARK: Calls

    func save() async {
        addLabel()
        let name = title.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !name.isEmpty else { error = String(localized: "Write the task's title."); return }
        busy = true
        defer { busy = false }
        do {
            if let task {
                var edit = EditTask()
                if name != task.title { edit.title = name }
                if text != (task.description ?? "") { edit.description = text }
                if status != task.status { edit.status = status }
                if priority != task.priority { edit.priority = priority }
                // An empty bot takes the task from its bot.
                if bot != task.bot { edit.bot = bot ?? "" }
                if labels != (task.labels ?? []) { edit.labels = labels }
                if parent != task.parent { edit.parent = parent ?? "" }
                if needs != (task.needs ?? []) { edit.needs = needs }
                if edit != EditTask() { changed(try await api.editTask(task.id, edit)) }
            } else {
                changed(try await api.newTask(NewTask(title: name, description: text.isEmpty ? nil : text, priority: priority, bot: bot, labels: labels.isEmpty ? nil : labels, parent: parent, needs: needs.isEmpty ? nil : needs)))
            }
            dismiss()
        } catch {
            self.error = error.localizedDescription
        }
    }

    func addPart(to task: BoardTask) async {
        let name = newPart.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !name.isEmpty else { return }
        busy = true
        defer { busy = false }
        do {
            changed(try await api.newTask(NewTask(title: name, parent: task.id)))
            newPart = ""
            error = nil
        } catch {
            self.error = error.localizedDescription
        }
    }

    func send() async {
        guard let task else { return }
        let words = comment.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !words.isEmpty else { return }
        busy = true
        defer { busy = false }
        do {
            changed(try await api.commentTask(task.id, text: words))
            comment = ""
            error = nil
        } catch {
            self.error = error.localizedDescription
        }
    }

    func delete() async {
        guard let task else { return }
        busy = true
        defer { busy = false }
        do {
            try await api.deleteTask(task.id)
            removed(task.id)
            dismiss()
        } catch {
            self.error = error.localizedDescription
        }
    }
}
