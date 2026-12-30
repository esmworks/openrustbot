import OrbKit
import SwiftUI

/// Brings a browser's or a password manager's exported passwords into the vault. What would be added is shown first;
/// nothing is kept until the person adds it, and the file's text goes nowhere but the server.
struct VaultImportSheet: View {
    let api: Api
    let saved: () async -> Void
    @State private var picking = false
    @State private var file: (name: String, csv: String)?
    @State private var preview: VaultImportResult?
    @State private var kept: UInt32?
    @State private var busy = false
    @State private var problem: String?
    @Environment(\.dismiss) private var dismiss

    /// How many rows of each list are shown; an export can hold thousands.
    static let shown = 50

    var body: some View {
        NavigationStack {
            Page(title: String(localized: "Import a passwords file")) {
                if let kept {
                    PageSection { PageRow(label: String(localized: "Sign-ins added to the vault: \(Int(kept))"), symbol: .check) }
                } else {
                    PageSection(footer: String(localized: "Choose the CSV file a browser or a password manager exported. You first see what would be added; nothing is saved until you confirm. The file goes nowhere but this server; delete it from your phone once imported.")) {
                        PageRow(label: file?.name ?? String(localized: "Choose a CSV file"), symbol: .file) { picking = true }
                    }
                    if busy { ProgressView().frame(maxWidth: .infinity) }
                    if let preview { found(preview) }
                }
                if let problem { VaultProblem(text: problem) }
            }
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button(kept == nil ? "Cancel" : "Done") { dismiss() } }
                if kept == nil, let count = preview?.add.count, count > 0 {
                    ToolbarItem(placement: .confirmationAction) {
                        Button("Add (\(count))") { Task { await add() } }.disabled(busy)
                    }
                }
            }
        }
        .interactiveDismissDisabled(busy)
        .fileImporter(isPresented: $picking, allowedContentTypes: [.commaSeparatedText, .plainText]) { result in
            switch result {
            case .success(let url): Task { await read(url) }
            case .failure(let why): problem = why.localizedDescription
            }
        }
    }

    @ViewBuilder func found(_ result: VaultImportResult) -> some View {
        PageSection(
            title: String(localized: "Sign-ins to add: \(result.add.count)"),
            footer: result.totpDropped > 0 ? String(localized: "Sign-ins whose authenticator could not be read: \(Int(result.totpDropped)). They are added without it.") : nil
        ) {
            ForEach(Array(result.add.prefix(Self.shown).enumerated()), id: \.element.line) { i, login in
                if i > 0 { RowDivider() }
                PageRow(label: login.site, value: login.hasTotp ? String(localized: "Authenticator") : nil, detail: login.username)
            }
            if result.add.count > Self.shown { more(result.add.count - Self.shown) }
        }
        if !result.skipped.isEmpty {
            PageSection(title: String(localized: "Rows to skip: \(result.skipped.count)")) {
                ForEach(Array(result.skipped.prefix(Self.shown).enumerated()), id: \.element.line) { i, row in
                    if i > 0 { RowDivider() }
                    PageRow(label: [String(localized: "Row \(Int(row.line))"), row.site].filter { !$0.isEmpty }.joined(separator: " · "), detail: why(row.reason))
                }
                if result.skipped.count > Self.shown { more(result.skipped.count - Self.shown) }
            }
        }
    }

    @ViewBuilder func more(_ count: Int) -> some View {
        RowDivider()
        PageRow(label: String(localized: "\(count) more"))
    }

    func why(_ reason: VaultImportReason) -> String {
        switch reason {
        case .notLogin: String(localized: "not a sign-in (a card or a note)")
        case .noPassword: String(localized: "no password")
        case .noUsername: String(localized: "no username")
        case .noSite: String(localized: "no web address")
        case .notHttps: String(localized: "not https; bots never type a password over a plain connection")
        case .duplicate: String(localized: "the file has it already")
        case .exists: String(localized: "already in the vault")
        case .tooLong, .unknown: String(localized: "too long")
        }
    }

    func read(_ url: URL) async {
        busy = true
        preview = nil
        file = nil
        problem = nil
        defer { busy = false }
        let csv: String
        do {
            // A file outside the app is readable only between these two calls.
            let opened = url.startAccessingSecurityScopedResource()
            defer { if opened { url.stopAccessingSecurityScopedResource() } }
            csv = try String(contentsOf: url, encoding: .utf8)
        } catch {
            problem = String(localized: "The file cannot be read: \(error.localizedDescription)")
            return
        }
        do {
            preview = try await api.importVaultLogins(csv: csv, apply: false)
            file = (url.lastPathComponent, csv)
        } catch { problem = error.localizedDescription }
    }

    func add() async {
        guard let file else { return }
        busy = true
        defer { busy = false }
        do {
            kept = try await api.importVaultLogins(csv: file.csv, apply: true).saved
            self.file = nil
            preview = nil
            problem = nil
            await saved()
        } catch { problem = error.localizedDescription }
    }
}
