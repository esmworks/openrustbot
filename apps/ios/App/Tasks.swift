import OrbKit
import SwiftUI

/// The columns the board shows; a task that "won't be done" folds under Done, as on the desktop.
enum BoardColumn: CaseIterable, Hashable {
    case todo, inProgress, inReview, blocked, done

    var title: String {
        switch self {
        case .todo: String(localized: "To do")
        case .inProgress: String(localized: "In progress")
        case .inReview: String(localized: "In review")
        case .blocked: String(localized: "Blocked")
        case .done: String(localized: "Done")
        }
    }

    func holds(_ status: TaskStatus) -> Bool {
        switch (self, status) {
        case (.todo, .todo), (.inProgress, .inProgress), (.inReview, .inReview), (.blocked, .blocked), (.done, .done), (.done, .wontDo): true
        default: false
        }
    }
}

extension TaskStatus {
    /// What a person can move a task to, in the order of the board.
    static let choices: [TaskStatus] = [.todo, .inProgress, .inReview, .blocked, .done, .wontDo]

    var title: String {
        switch self {
        case .todo: String(localized: "To do")
        case .inProgress: String(localized: "In progress")
        case .inReview: String(localized: "In review")
        case .blocked: String(localized: "Blocked")
        case .done: String(localized: "Done")
        case .wontDo: String(localized: "Won't do")
        case .unknown: String(localized: "Unknown")
        }
    }
}

extension TaskPriority {
    static let choices: [TaskPriority] = [.low, .normal, .high, .urgent]

    var title: String {
        switch self {
        case .low: String(localized: "Low")
        case .normal: String(localized: "Normal")
        case .high: String(localized: "High")
        case .urgent: String(localized: "Urgent")
        case .unknown: String(localized: "Unknown")
        }
    }

    /// A task of the usual priority carries no mark, so the ones that matter stand out.
    var tint: Color {
        switch self {
        case .urgent: Palette.destructive
        case .high: Palette.amber
        default: Palette.mutedText
        }
    }
}

/// Which task sheet is open: a new one, or one of the board by its id.
enum TaskSheet: Identifiable {
    case new
    case edit(String)

    var id: String { taskId ?? "new" }

    var taskId: String? {
        if case .edit(let id) = self { id } else { nil }
    }
}

/// The person's board, a column at a time: pick the column, read its cards, open one to edit it.
struct TasksView: View {
    let store: ChatStore
    let api: Api
    let openChat: (String) -> Void
    @State private var column = BoardColumn.todo
    @State private var sheet: TaskSheet?
    @State private var problem: String?
    @State private var loaded = false
    @State private var find = ""

    var body: some View {
        VStack(spacing: 0) {
            if store.tasks.count > 8 || !find.isEmpty {
                SearchBox(prompt: String(localized: "Find: words, label, #12"), text: $find).padding(.horizontal, 16).padding(.top, 10)
            }
            columns
            ScrollView {
                VStack(alignment: .leading, spacing: 12) {
                    if let problem {
                        Text(problem).font(.system(size: 15)).foregroundStyle(Palette.destructive)
                    }
                    let list = tasks(in: column)
                    if list.isEmpty && loaded {
                        Text("Empty").font(.system(size: 15)).foregroundStyle(Palette.mutedText).frame(maxWidth: .infinity).padding(.top, 40)
                    }
                    ForEach(list, id: \.id) { task in
                        Button { sheet = .edit(task.id) } label: { TaskCard(task: task, store: store) }
                            .buttonStyle(.plain)
                    }
                }
                .padding(16)
                .padding(.bottom, 24)
            }
            .refreshable { await load() }
        }
        .background(Palette.background)
        .pageBar(String(localized: "Tasks"))
        .toolbar {
            ToolbarItem(placement: .topBarTrailing) {
                IconButton(symbol: .plus, label: "New task") { sheet = .new }
            }
        }
        .sheet(item: $sheet) { which in
            TaskEditor(store: store, api: api, taskId: which.taskId, openChat: { chat in
                sheet = nil
                openChat(chat)
            }, changed: put, removed: drop)
        }
        .task { await load() }
    }

    /// The columns as a scrolling row of choices; five labels with counts do not fit a phone's width side by side.
    var columns: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 6) {
                ForEach(BoardColumn.allCases, id: \.self) { c in
                    let on = c == column
                    Button { column = c } label: {
                        HStack(spacing: 6) {
                            Text(c.title).font(.system(size: 15, weight: on ? .semibold : .regular))
                            Text("\(tasks(in: c).count)").font(.system(size: 13)).foregroundStyle(on ? Palette.onPrimary.opacity(0.7) : Palette.mutedText)
                        }
                        .foregroundStyle(on ? Palette.onPrimary : Palette.foreground)
                        .padding(.horizontal, 12)
                        .frame(minHeight: 36)
                        .background(on ? Palette.primary : Palette.muted, in: RoundedRectangle(cornerRadius: 10))
                    }
                    .buttonStyle(.plain)
                    .accessibilityAddTraits(on ? .isSelected : [])
                }
            }
            .padding(.horizontal, 16)
            .padding(.vertical, 10)
        }
    }

    func tasks(in column: BoardColumn) -> [BoardTask] {
        store.tasks.filter { column.holds($0.status) && shows($0) }.sorted { $0.position < $1.position }
    }

    /// Whether a task holds every word looked for, in any of its words, labels, its bot's name or its number.
    func shows(_ task: BoardTask) -> Bool {
        let bot = store.bots.first { $0.id == task.bot }?.name ?? ""
        let said = ([task.title, task.description ?? "", bot, "#\(task.number)"] + (task.labels ?? [])).joined(separator: "\n")
        return find.split(whereSeparator: \.isWhitespace).allSatisfy { holds(said, typed: String($0)) }
    }

    func load() async {
        do {
            store.setTasks(try await api.tasks())
            problem = nil
        } catch {
            if !Task.isCancelled { problem = error.localizedDescription }
        }
        loaded = true
    }

    /// A task the server returned, put in the list at once; the feed's event for it that follows changes nothing.
    func put(_ task: BoardTask) {
        var list = store.tasks
        if let i = list.firstIndex(where: { $0.id == task.id }) { list[i] = task } else { list.append(task) }
        store.setTasks(list)
    }

    func drop(_ id: String) {
        store.setTasks(store.tasks.filter { $0.id != id })
    }
}

/// One task on the board: its number and title, its priority, its bot's face and its labels.
struct TaskCard: View {
    let task: BoardTask
    let store: ChatStore

    var body: some View {
        VStack(alignment: .leading, spacing: 8) {
            HStack(alignment: .firstTextBaseline, spacing: 8) {
                Text("#\(Int(task.number))").font(.system(size: 15, weight: .medium)).foregroundStyle(Palette.mutedText)
                Text(task.title).font(.system(size: 17, weight: .medium)).foregroundStyle(Palette.foreground)
                    .multilineTextAlignment(.leading).frame(maxWidth: .infinity, alignment: .leading)
                if let bot = store.bots.first(where: { $0.id == task.bot }) {
                    BotAvatar(id: bot.id, name: bot.name, avatar: bot.avatar, color: bot.color, size: 28)
                }
            }
            HStack(spacing: 8) {
                if task.priority != .normal {
                    Label(task.priority.title, glyph: .flag, size: 16)
                        .font(.system(size: 13, weight: .medium)).foregroundStyle(task.priority.tint)
                }
                ForEach(task.labels ?? [], id: \.self) { label in
                    Text(label).font(.system(size: 13)).foregroundStyle(Palette.mutedText)
                        .padding(.horizontal, 8).padding(.vertical, 2)
                        .background(Palette.muted, in: RoundedRectangle(cornerRadius: 6))
                }
                TaskMarks(task: task, tasks: store.tasks)
                Spacer(minLength: 0)
                if let n = task.comments?.count, n > 0 {
                    Label("\(n)", glyph: .messageCircle, size: 16).font(.system(size: 13)).foregroundStyle(Palette.mutedText)
                }
            }
        }
        .padding(14)
        .frame(maxWidth: .infinity, alignment: .leading)
        .background(Palette.card, in: RoundedRectangle(cornerRadius: 16))
        .overlay(RoundedRectangle(cornerRadius: 16).stroke(Palette.border, lineWidth: 1 / UIScreen.main.scale))
        .contentShape(RoundedRectangle(cornerRadius: 16))
    }
}
