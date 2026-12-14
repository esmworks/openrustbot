import OrbKit
import SwiftUI

/// The routine's saved versions, the newest first: each save that changed its instructions, steps or model is kept,
/// with how the runs made with it went. Restoring writes a version into the routine's page; a save keeps it.
struct RoutineVersionsPage: View {
    let api: Api
    let routine: Routine
    /// Writes a version into the routine's page: whole, or its instructions only.
    let restore: (RoutineVersion, Bool) -> Void

    struct Opened: Hashable, Identifiable {
        let index: Int
        var id: Int { index }
    }

    @State private var versions: [RoutineVersion]?
    @State private var problem: String?
    @State private var opened: Opened?

    var body: some View {
        Page(title: String(localized: "Saved versions")) {
            if let versions {
                PageSection(footer: String(localized: "Each save that changed its instructions, steps or model is kept. Restoring writes that version into the page; save to keep it.")) {
                    if versions.isEmpty {
                        PageRow(label: String(localized: "No version is saved yet."))
                    }
                    ForEach(Array(versions.enumerated()), id: \.element.id) { i, v in
                        if i > 0 { RowDivider() }
                        PageRow(label: Self.about(v, current: i == 0), detail: v.prompt.split(separator: "\n").first.map(String.init)) { opened = Opened(index: i) }
                    }
                }
            } else if problem == nil {
                PageSection { PageRow(label: String(localized: "Reading…")) }
            }
            if let problem { ProblemLine(text: problem) }
        }
        .navigationDestination(item: $opened) { o in
            if let versions, versions.indices.contains(o.index) {
                RoutineVersionView(version: versions[o.index], before: versions.indices.contains(o.index + 1) ? versions[o.index + 1] : nil,
                                   current: o.index == 0, restore: restore)
            }
        }
        .task {
            do { versions = try await api.routineVersions(routine.id) } catch { if !Task.isCancelled { problem = error.localizedDescription } }
        }
    }

    /// Its time, steps, model and how its runs went, on one line.
    static func about(_ v: RoutineVersion, current: Bool) -> String {
        var parts = [RoutineRunsSection.time(v.at)]
        if current { parts.append(String(localized: "Current")) }
        let steps = (v.steps ?? []).count
        if steps > 0 { parts.append(steps == 1 ? String(localized: "1 step") : String(localized: "\(steps) steps")) }
        if let m = v.model { parts.append(m) }
        if let st = v.stats, st.runs > 0 {
            parts.append(String(localized: "\(Int(st.runs)) runs: \(Int(st.ok)) done, \(Int(st.failed)) failed"))
        }
        return parts.joined(separator: " · ")
    }
}

/// One saved version: what changed from the one before it, its instructions and steps, and restoring it.
struct RoutineVersionView: View {
    let version: RoutineVersion
    let before: RoutineVersion?
    let current: Bool
    let restore: (RoutineVersion, Bool) -> Void

    var body: some View {
        Page(title: RoutineRunsSection.time(version.at)) {
            if let before {
                PageSection(title: String(localized: "What changed")) {
                    let lines = Self.changes(from: before, to: version)
                    ForEach(Array(lines.enumerated()), id: \.offset) { i, line in
                        if i > 0 { RowDivider() }
                        PageRow(label: line)
                    }
                }
            }
            PageSection(title: String(localized: "Instructions")) {
                Text(version.prompt).font(.system(size: 16)).foregroundStyle(Palette.foreground).textSelection(.enabled)
                    .frame(maxWidth: .infinity, alignment: .leading).padding(16)
            }
            let steps = version.steps ?? []
            if !steps.isEmpty {
                PageSection(title: String(localized: "Steps")) {
                    ForEach(Array(steps.enumerated()), id: \.offset) { i, s in
                        if i > 0 { RowDivider() }
                        PageRow(label: RoutineStepsPage.label(of: s, at: i), detail: RoutineStepsPage.summary(of: s, in: steps, bots: []))
                    }
                }
            }
            if !current {
                PageSection {
                    PageRow(label: String(localized: "Restore"), detail: String(localized: "Its instructions, steps, model and checks."), symbol: .history) { restore(version, true) }
                    RowDivider()
                    PageRow(label: String(localized: "Instructions only"), symbol: .scrollText) { restore(version, false) }
                }
            }
        }
    }

    /// What a save changed, a line each; one that changed nothing the version holds says so.
    static func changes(from a: RoutineVersion, to b: RoutineVersion) -> [String] {
        var lines: [String] = []
        if a.prompt != b.prompt { lines.append(String(localized: "The instructions changed.")) }
        if a.model != b.model {
            let bots = String(localized: "the bot's own")
            lines.append(String(localized: "Model: \(a.model ?? bots) → \(b.model ?? bots)"))
        }
        let old = a.steps ?? [], new = b.steps ?? []
        for (i, s) in new.enumerated() {
            let title = RoutineStepsPage.title(of: s.kind)
            if let was = old.first(where: { $0.id == s.id }) {
                if was != s { lines.append(String(localized: "Step \(i + 1) changed: \(title)")) }
            } else {
                lines.append(String(localized: "Step \(i + 1) added: \(title)"))
            }
        }
        for s in old where !new.contains(where: { $0.id == s.id }) {
            lines.append(String(localized: "Step taken out: \(RoutineStepsPage.title(of: s.kind))"))
        }
        if let ca = a.checks, let cb = b.checks, ca != cb { lines.append(String(localized: "The checks made before a run changed.")) }
        return lines.isEmpty ? [String(localized: "This save changed nothing in the instructions, steps or model.")] : lines
    }
}
