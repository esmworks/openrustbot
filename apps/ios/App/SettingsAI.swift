import OrbKit
import SwiftUI

/// The models the server's bots think with: for those who look after the server, its fallback and advisor models and
/// what a turn's context may cost; for everyone, their own keys for the model providers.
struct ProviderSettings: View {
    let api: Api
    /// The person's own bots that work.
    let bots: [Bot]
    let manages: Bool
    @State private var providers: [Provider] = []
    @State private var problem: String?
    @State private var editing: Provider?

    var body: some View {
        if manages {
            ModelDefaultsCard(api: api)
        }
        BotModelsSection(api: api, bots: bots)
        if manages {
            SubscriptionsSection(api: api)
        }
        PageSection(
            title: String(localized: "Your keys"),
            footer: String(localized: "Your bots use your own key for a provider; the key stays on the server and is never shown again.")
        ) {
            if providers.isEmpty {
                PageRow(label: problem ?? String(localized: "Loading…"))
            }
            ForEach(Array(providers.enumerated()), id: \.element.id) { i, p in
                if i > 0 { RowDivider() }
                PageRow(label: p.name, value: p.set ? String(localized: "Set") : String(localized: "Not set")) { editing = p }
            }
        }
        .task { await load() }
        .sheet(item: $editing) { p in
            ProviderKeySheet(provider: p, api: api) { await load() }
        }
    }

    func load() async {
        do {
            providers = try await api.providers()
            problem = nil
        } catch {
            problem = error.localizedDescription
        }
    }
}

extension Provider: @retroactive Identifiable {}

/// A provider's key: written once, sent to the server, never read back; or removed.
private struct ProviderKeySheet: View {
    let provider: Provider
    let api: Api
    let changed: () async -> Void
    @Environment(\.dismiss) private var dismiss
    @State private var key = ""
    @State private var baseUrl = ""
    @State private var busy = false
    @State private var problem: String?

    /// The person's own OpenAI-compatible service, which takes an address and may need no key.
    var custom: Bool { provider.id == "custom" }

    var body: some View {
        NavigationStack {
            Page(title: provider.name) {
                PageSection {
                    if custom {
                        SettingsFieldRow(label: String(localized: "Address"), text: $baseUrl, placeholder: "https://…/v1", keyboard: .URL)
                        RowDivider()
                    }
                    VStack(alignment: .leading, spacing: 4) {
                        Text("API key").font(.system(size: 15, weight: .medium)).foregroundStyle(Palette.mutedText)
                        SecureField(provider.set ? String(localized: "Write a new key to change it") : "", text: $key)
                            .font(.system(size: 17))
                            .textInputAutocapitalization(.never)
                            .autocorrectionDisabled()
                    }
                    .padding(.horizontal, 16)
                    .padding(.vertical, 10)
                }
                Button("Save") { Task { await save() } }
                    .buttonStyle(PrimaryButton())
                    .disabled(busy || (key.isEmpty && !(custom && !baseUrl.isEmpty)))
                if provider.set {
                    Button("Remove the key", role: .destructive) { Task { await remove() } }
                        .buttonStyle(GhostButton())
                        .disabled(busy)
                }
                if let problem { SettingsNote(text: problem, failed: true) }
            }
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Cancel") { dismiss() } }
            }
        }
        .onAppear { baseUrl = provider.baseUrl ?? "" }
    }

    func save() async {
        busy = true
        defer { busy = false }
        do {
            let k = key.trimmingCharacters(in: .whitespaces)
            let url = baseUrl.trimmingCharacters(in: .whitespaces)
            _ = try await api.setProvider(provider.id, SetProvider(key: k.isEmpty ? nil : k, baseUrl: custom && !url.isEmpty ? url : nil))
            await changed()
            dismiss()
        } catch {
            problem = error.localizedDescription
        }
    }

    func remove() async {
        busy = true
        defer { busy = false }
        do {
            try await api.deleteProvider(provider.id)
            await changed()
            dismiss()
        } catch {
            problem = error.localizedDescription
        }
    }
}

/// What the person's bots know of them: the notes about them every bot reads, and how notes are kept.
struct MemoryNotesSettings: View {
    let api: Api
    let open: (MainView.Route) -> Void
    @State private var notes: [Note] = []
    @State private var loaded = false
    @State private var problem: String?

    var body: some View {
        PageSection(
            title: String(localized: "Notes about you"),
            footer: String(localized: "Every bot reads these. A bot's own notes are on its page.")
        ) {
            if notes.isEmpty {
                PageRow(label: problem ?? (loaded ? String(localized: "No notes about you yet.") : String(localized: "Loading…")))
            }
            ForEach(Array(notes.enumerated()), id: \.element.id) { i, note in
                if i > 0 { RowDivider() }
                PageRow(label: note.text, symbol: note.essential ? .pin : .stickyNote)
                    .swipeToDelete(String(localized: "Forget")) { forget(note) }
            }
        }
        .task {
            do {
                notes = try await api.notes(bot: nil).notes
            } catch {
                problem = error.localizedDescription
            }
            loaded = true
        }
        LearnedCards(api: api, open: open)
        MemorySettingsSection(api: api)
    }

    func forget(_ note: Note) {
        Task {
            do {
                try await api.forgetNote(note.id)
                notes.removeAll { $0.id == note.id }
                problem = nil
            } catch {
                problem = error.localizedDescription
            }
        }
    }
}
