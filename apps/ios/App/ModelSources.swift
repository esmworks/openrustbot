import OrbKit
import SwiftUI

/// The places the person's models can come from, read once for a page that offers them.
struct ModelSources {
    var agents: [ModelSource] = []
    var providers: [ModelSource] = []

    static func load(_ api: Api) async throws -> ModelSources {
        let providers = try await api.providers().filter(\.set).map { ModelSource(id: $0.id, name: $0.name, provider: true) }
        let agents = ((try? await api.agents()) ?? []).filter(\.installed).map { ModelSource(id: $0.id, name: $0.name, provider: false) }
        return ModelSources(agents: [.claude, .codex] + agents, providers: providers)
    }

    var all: [ModelSource] { agents + providers }
}

/// Two rows that pick where a model comes from and then which one. An agent's own default is offered as such; a
/// provider has none, so its model must be picked.
struct ModelSourceRows: View {
    let api: Api
    let label: String
    /// What stands for no choice at all, such as "Off"; without it a source is always picked.
    var none: String?
    let sources: [ModelSource]
    @Binding var source: String
    @Binding var model: String
    /// The effort beside the model; none for a choice that carries no effort.
    var effort: Binding<String>?

    var now: ModelSource? { sources.first { $0.id == source } }

    var body: some View {
        VStack(spacing: 0) {
            MenuRow(label: label, value: now?.name ?? (source.isEmpty ? none ?? "" : source)) {
                if let none { MenuChoice(title: none, picked: source.isEmpty) { pick("") } }
                ForEach(sources) { s in MenuChoice(title: s.name, picked: s.id == source) { pick(s.id) } }
            }
            if let now {
                RowDivider()
                if now.provider {
                    ProviderModelRow(api: api, provider: now.id, model: $model)
                } else {
                    ModelPicker(api: api, engine: now.id, model: $model, effort: effort ?? .constant(""), showsEffort: effort != nil)
                }
            } else if !source.isEmpty {
                // A source whose key was taken away since: its model still shows, so that the choice can be read.
                RowDivider()
                PageRow(label: String(localized: "Model"), value: model)
            }
        }
    }

    func pick(_ id: String) {
        guard id != source else { return }
        source = id
        model = ""
        effort?.wrappedValue = ""
    }
}

/// A provider's models to pick from; written by hand where the provider lists none.
struct ProviderModelRow: View {
    let api: Api
    let provider: String
    var hint = ""
    @Binding var model: String
    @State private var list: ModelList?
    @State private var why: String?

    var body: some View {
        VStack(spacing: 0) {
            if let list, !list.models.isEmpty {
                ModelListRow(list: list.models, model: $model)
            } else if list == nil, why == nil {
                PageRow(label: String(localized: "Model"), value: String(localized: "Reading models…"))
            } else {
                SettingsFieldRow(label: String(localized: "Model"), text: $model, placeholder: hint)
                if let why {
                    RowDivider()
                    ProblemLine(text: String(localized: "Could not read the list: \(why)")).padding(.vertical, 10)
                }
            }
        }
        .task(id: provider) {
            (list, why) = (nil, nil)
            do {
                let found = try await api.providerModels(provider)
                why = found.models.isEmpty ? found.error : nil
                list = found
            } catch { why = error.localizedDescription }
        }
    }
}

/// A model picked from a list that may hold hundreds: a page with a search, rather than a menu to scroll through.
private struct ModelListRow: View {
    let list: [ModelChoice]
    @Binding var model: String
    @State private var open = false
    @State private var find = ""

    var body: some View {
        PageRow(label: String(localized: "Model"),
                value: model.isEmpty ? String(localized: "Pick a model") : list.first { $0.id == model }?.name ?? model) { open = true }
            .sheet(isPresented: $open) {
                NavigationStack {
                    List(shown, id: \.id) { m in
                        Button {
                            model = m.id
                            open = false
                        } label: {
                            HStack {
                                VStack(alignment: .leading, spacing: 2) {
                                    Text(verbatim: m.name).font(.system(size: 17)).foregroundStyle(Palette.foreground)
                                    if m.name != m.id { Text(verbatim: m.id).font(.system(size: 14)).foregroundStyle(Palette.mutedText) }
                                }
                                Spacer()
                                if m.id == model { Glyph.check.image(20).foregroundStyle(Palette.foreground) }
                            }
                        }
                    }
                    .searchable(text: $find, placement: .navigationBarDrawer(displayMode: .always))
                    .navigationTitle(Text("Pick a model"))
                    .navigationBarTitleDisplayMode(.inline)
                    .toolbar { ToolbarItem(placement: .cancellationAction) { Button("Cancel") { open = false } } }
                }
            }
    }

    var shown: [ModelChoice] {
        let words = find.split(whereSeparator: \.isWhitespace)
        return list.filter { m in !m.id.isEmpty && words.allSatisfy { "\(m.name) \(m.id)".localizedStandardContains($0) } }
    }
}
