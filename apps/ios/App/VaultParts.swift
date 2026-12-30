import OrbKit
import SwiftUI

/// One kind of thing the vault keeps, as a card: its rows, a button to add one, and what went wrong under it.
struct VaultCard<Item, Row: View>: View {
    let title: String
    let about: String
    let none: String
    let add: String
    /// None until the first read is back.
    let items: [Item]?
    let id: KeyPath<Item, String>
    let problem: String?
    let adding: () -> Void
    @ViewBuilder let row: (Item) -> Row

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            PageSection(title: title, footer: about) {
                if let items {
                    if items.isEmpty { PageRow(label: none) }
                    ForEach(items, id: id) { item in
                        row(item)
                        RowDivider()
                    }
                    if items.isEmpty { RowDivider() }
                    PageRow(label: add, symbol: .plus, action: adding)
                } else if problem == nil {
                    ProgressView().frame(maxWidth: .infinity, minHeight: 52)
                }
            }
            if let problem { VaultProblem(text: problem) }
        }
    }
}

/// A form of the vault over the page, with Cancel and Save. It stays open with what was typed when the server refuses.
struct VaultForm<Fields: View>: View {
    let title: String
    var save = String(localized: "Save")
    var ready = true
    let work: () async throws -> Void
    @ViewBuilder let fields: Fields
    @State private var busy = false
    @State private var problem: String?
    @Environment(\.dismiss) private var dismiss

    var body: some View {
        NavigationStack {
            Page(title: title) {
                fields
                if let problem { VaultProblem(text: problem) }
            }
            .scrollDismissesKeyboard(.interactively)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } }
                ToolbarItem(placement: .confirmationAction) {
                    if busy {
                        ProgressView()
                    } else {
                        Button(save) { Task { await run() } }.disabled(!ready)
                    }
                }
            }
        }
        .interactiveDismissDisabled(busy)
    }

    func run() async {
        busy = true
        defer { busy = false }
        do {
            try await work()
            dismiss()
        } catch {
            problem = error.localizedDescription
        }
    }
}

/// The sites where a card or a contact is used without asking; one switched off is asked about again.
struct VaultSites: View {
    let sites: [String]
    @Binding var forget: Set<String>

    var body: some View {
        if !sites.isEmpty {
            PageSection(
                title: String(localized: "Used without asking on:"),
                footer: String(localized: "Turn a site off to be asked again there; it is forgotten when you save.")
            ) {
                ForEach(Array(sites.enumerated()), id: \.element) { i, site in
                    if i > 0 { RowDivider() }
                    ToggleRow(label: site, isOn: Binding { !forget.contains(site) } set: { on in
                        if on { forget.remove(site) } else { forget.insert(site) }
                    })
                }
            }
        }
    }
}

/// A form's text as the server takes it: without the spaces around it.
extension String {
    var typed: String { trimmingCharacters(in: .whitespacesAndNewlines) }
    /// The text without the spaces around it, or nothing when that leaves none.
    var typedOrNone: String? { typed.vaultNonEmpty }
}
