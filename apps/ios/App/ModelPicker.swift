import OrbKit
import SwiftUI

/// The rows that choose a bot's model and, when the model takes one, how hard it thinks. The models are the ones the
/// server lists for the engine; "Default" leaves the choice to the engine. Put the rows in a `PageSection`.
struct ModelPicker: View {
    let api: Api
    /// `bot.engine ?? "claude"`: `claude`, `codex` or another agent's id.
    let engine: String
    /// The added account whose models are listed; empty for the server's own sign-in.
    var account = ""
    /// The model's id; empty for the engine's default.
    @Binding var model: String
    /// One of the efforts; empty runs at the server's default, medium.
    @Binding var effort: String
    /// Whether the effort is chosen here too; a routine's model takes its bot's effort.
    var showsEffort = true
    @State private var list: ModelList?
    @State private var failure: String?

    /// The efforts in the order the server names them.
    static let efforts = ["low", "medium", "high", "xhigh", "max"]

    var body: some View {
        VStack(spacing: 0) {
            if let list, !list.models.isEmpty {
                MenuRow(label: String(localized: "Model"), value: shown) {
                    MenuChoice(title: byDefault, picked: model.isEmpty) { model = "" }
                    // Claude lists its default with an empty id, to say which efforts it takes; "Default" stands for it.
                    ForEach(list.models.filter { !$0.id.isEmpty }, id: \.id) { choice in
                        MenuChoice(title: choice.name, picked: model == choice.id) { model = choice.id }
                    }
                }
            } else if list == nil && failure == nil {
                PageRow(label: String(localized: "Model"), value: String(localized: "Reading models…"))
            } else {
                // A list that did not come, or an empty one, must not stop the person naming a model by hand.
                TextRow(title: String(localized: "Model"), text: $model, capitalization: .never)
                if let failure {
                    RowDivider()
                    ProblemLine(text: failure).padding(.vertical, 10)
                } else {
                    RowDivider()
                    PageRow(label: String(localized: "No models listed"))
                }
            }
            if showsEffort, !takes.isEmpty {
                RowDivider()
                // A bot that names no effort runs at medium, the server's default, or at the first it takes.
                let shown = effort.isEmpty ? (takes.contains("medium") ? "medium" : takes.first ?? "") : effort
                MenuRow(label: String(localized: "Effort"), value: Self.name(of: shown)) {
                    ForEach(takes, id: \.self) { e in
                        MenuChoice(title: Self.name(of: e), picked: shown == e) { effort = e }
                    }
                }
            }
        }
        .task(id: [engine, account]) { await load() }
        // A model that does not take the effort set leaves the effort to the model, so the server is not sent a pair
        // it would turn down.
        .onChange(of: model) { _, _ in dropUnusedEffort() }
        .onChange(of: list) { _, _ in dropUnusedEffort() }
    }

    /// The default, with the model it stands for now when the server says.
    var byDefault: String {
        guard let named = list?.models.first(where: \.id.isEmpty)?.standsFor else { return String(localized: "Default") }
        return String(localized: "Default (\(named))")
    }

    /// The model's name for the row: the listed name, else the id as it was written.
    var shown: String {
        if model.isEmpty { return byDefault }
        return list?.models.first { $0.id == model }?.name ?? model
    }

    /// The efforts the model takes: from its list entry, every effort while that is not known, none when it takes none.
    var takes: [String] {
        let entry = list?.models.first { $0.id == model }
        return (entry?.efforts ?? Self.efforts).filter { Self.efforts.contains($0) }
    }

    func dropUnusedEffort() {
        if !effort.isEmpty, !takes.contains(effort) { effort = "" }
    }

    func load() async {
        list = nil
        failure = nil
        do {
            let found = try await api.models(engine: engine, account: account)
            if let error = found.error, found.models.isEmpty {
                failure = String(localized: "Could not read the list: \(error)")
            }
            list = found
        } catch {
            failure = String(localized: "Could not read the list: \(error.localizedDescription)")
        }
    }

    static func name(of effort: String) -> String {
        switch effort {
        case "low": String(localized: "Low")
        case "medium": String(localized: "Medium")
        case "high": String(localized: "High")
        case "xhigh": String(localized: "Extra high")
        case "max": String(localized: "Max")
        default: effort
        }
    }
}
