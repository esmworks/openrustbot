import OrbKit
import SwiftUI

/// Which link a task is being picked for.
enum TaskLink: String, Identifiable {
    case partOf, waitsFor
    var id: String { rawValue }
}

extension [BoardTask] {
    func parts(of id: String) -> [BoardTask] { filter { $0.parent == id }.sorted { $0.number < $1.number } }

    /// Whether a task `task` waits for is not done yet, as the server sees it.
    func holds(_ task: BoardTask) -> Bool {
        task.status == .todo && (task.needs ?? []).contains { id in first { $0.id == id }.map { $0.status != .done } ?? false }
    }

    /// The open tasks `task` can be linked to, the newest first: not itself, one linked already, or one that leads back to
    /// it, which the server refuses.
    func linkable(from task: String?, chosen: [String], link: TaskLink) -> [BoardTask] {
        filter { other in
            guard other.status != .done, other.status != .wontDo else { return false }
            if link == .waitsFor && chosen.contains(other.id) { return false }
            return task.map { !leads(from: other.id, to: $0, link: link) } ?? true
        }
        .sorted { $0.number > $1.number }
    }

    private func leads(from: String, to: String, link: TaskLink) -> Bool {
        var seen = Set<String>(), open = [from]
        while let id = open.popLast() {
            if id == to { return true }
            guard seen.insert(id).inserted, let task = first(where: { $0.id == id }) else { continue }
            switch link {
            case .partOf: if let parent = task.parent { open.append(parent) }
            case .waitsFor: open.append(contentsOf: task.needs ?? [])
            }
        }
        return false
    }
}

/// A task as its number and title on one line, struck through by colour once closed.
struct TaskLine: View {
    let task: BoardTask

    var body: some View {
        let closed = task.status == .done || task.status == .wontDo
        HStack(alignment: .firstTextBaseline, spacing: 8) {
            Text("#\(Int(task.number))").font(.system(size: 15)).foregroundStyle(Palette.mutedText)
            Text(task.title).font(.system(size: 17)).foregroundStyle(closed ? Palette.mutedText : Palette.foreground)
                .multilineTextAlignment(.leading).lineLimit(2)
        }
    }
}

/// What a card says of its task's links: the one it is part of, how many of its parts are done, that it waits.
struct TaskMarks: View {
    let task: BoardTask
    let tasks: [BoardTask]

    var body: some View {
        let parts = tasks.parts(of: task.id)
        HStack(spacing: 8) {
            if let parent = tasks.first(where: { $0.id == task.parent }) { Text("part of #\(Int(parent.number))") }
            if !parts.isEmpty { Text("\(parts.filter { $0.status == .done }.count) of \(parts.count) subtasks done") }
            if tasks.holds(task) { Text("waiting") }
        }
        .font(.system(size: 13)).foregroundStyle(Palette.mutedText)
    }
}

/// A task's parts with where each stands, and a field that adds one.
struct TaskParts: View {
    let store: ChatStore
    let task: BoardTask
    @Binding var title: String
    let busy: Bool
    let add: () -> Void

    var body: some View {
        PageSection(title: String(localized: "Subtasks")) {
            ForEach(store.tasks.parts(of: task.id), id: \.id) { part in
                HStack(spacing: 8) {
                    TaskLine(task: part)
                    Spacer(minLength: 8)
                    Text(part.status.title).font(.system(size: 13)).foregroundStyle(Palette.mutedText)
                }
                .padding(.horizontal, 16).padding(.vertical, 10)
                .frame(minHeight: 44)
                RowDivider()
            }
            TextField(String(localized: "Add a subtask"), text: $title)
                .font(.system(size: 17)).padding(16)
                .submitLabel(.done)
                .disabled(busy)
                .onSubmit(add)
        }
    }
}

/// Picks one of the board's open tasks by its words or number.
struct TaskPicker: View {
    let tasks: [BoardTask]
    let pick: (String) -> Void
    @Environment(\.dismiss) private var dismiss
    @State private var find = ""

    var found: [BoardTask] {
        let words = find.split(separator: " ")
        return tasks.filter { task in words.allSatisfy { "#\(Int(task.number)) \(task.title)".localizedStandardContains($0) } }
    }

    var body: some View {
        NavigationStack {
            List(found, id: \.id) { task in
                Button {
                    pick(task.id)
                    dismiss()
                } label: { TaskLine(task: task) }
            }
            .overlay { if found.isEmpty { Text("No open task matches.").foregroundStyle(Palette.mutedText) } }
            .searchable(text: $find, placement: .navigationBarDrawer(displayMode: .always), prompt: Text("Find a task: words or #12"))
            .navigationTitle(Text("Tasks"))
            .navigationBarTitleDisplayMode(.inline)
            .toolbar { ToolbarItem(placement: .topBarLeading) { Button("Close") { dismiss() } } }
        }
    }
}
