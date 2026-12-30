import OrbKit
import SwiftUI
import UniformTypeIdentifiers

/// Brings a backup of the earlier Leaf Bot app to the server; its owner's alone, as it holds everyone's work there.
struct LeafbotImportSection: View {
    let api: Api
    @State private var picking = false
    @State private var file: URL?
    @State private var password = ""
    @State private var state: LeafbotImport?
    @State private var busy = false
    @State private var why: String?
    /// Counts the imports followed, so that a new one starts a new watch.
    @State private var watch = 0

    var working: Bool { busy || state?.state == .running }

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            PageSection(
                title: String(localized: "Import from Leaf Bot"),
                footer: String(localized: "Brings a backup of the earlier Leaf Bot app to this server: bots, chats, notes, skills, routines, tasks, apps, tables and dashboards. Make the backup in that app's Settings › Import and backup. Routines come in off; what cannot come over is listed when the import ends.")
            ) {
                PageRow(label: String(localized: "Choose backup…"), detail: file?.lastPathComponent ?? String(localized: "No backup chosen"), symbol: .file) { picking = true }
                RowDivider()
                VaultFieldRow(label: String(localized: "The backup's password"), text: $password, secure: true)
                RowDivider()
                PageRow(label: String(localized: "Import"), symbol: .download, action: file == nil || password.isEmpty || working ? nil : { start() })
            }
            .disabled(working)
            if working { SettingsNote(text: String(localized: "Sending the backup and importing it; this can take a while for a large one.")) }
            if let why { SettingsNote(text: why, failed: true) }
            if let state, state.state == .failed {
                SettingsNote(text: [String(localized: "The import did not go through"), state.error].compactMap { $0 }.joined(separator: ": "), failed: true)
            }
            if let state, state.state == .done {
                PageSection(title: String(localized: "What the import did")) {
                    ForEach(Array((state.lines ?? []).enumerated()), id: \.offset) { i, line in
                        if i > 0 { RowDivider() }
                        PageRow(label: line)
                    }
                }
            }
        }
        .fileImporter(isPresented: $picking, allowedContentTypes: [UTType(filenameExtension: "ybk") ?? .data, .data]) { result in
            switch result {
            case .success(let url): (file, why) = (url, nil)
            case .failure(let error): why = String(localized: "The file could not be chosen: \(error.localizedDescription)")
            }
        }
        // One that runs already, started here or on the desktop, is followed until it ends.
        .task(id: watch) {
            while !Task.isCancelled {
                guard let now = try? await api.leafbotImport() else { return }
                state = now
                if now.state != .running { return }
                try? await Task.sleep(for: .seconds(1))
            }
        }
    }

    func start() {
        guard let file, !busy else { return }
        busy = true
        why = nil
        Task {
            defer { busy = false }
            do {
                // The file may be in another app's folder, which is open to this one only while it is asked for.
                let opened = file.startAccessingSecurityScopedResource()
                defer { if opened { file.stopAccessingSecurityScopedResource() } }
                // Read as it goes out rather than whole: a backup can be larger than the phone's memory.
                let data = try Data(contentsOf: file, options: .alwaysMapped)
                try await api.startLeafbotImport(StartLeafbotImport(upload: api.sendLeafbot(data).upload, password: password))
                password = ""
                watch += 1
            } catch { why = error.localizedDescription }
        }
    }
}
