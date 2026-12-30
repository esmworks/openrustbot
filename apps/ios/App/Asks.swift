import SwiftUI

/// Something asked once more before it is done.
struct Ask {
    let title: String
    let words: String
    let yes: String
    /// Whether it takes something away that does not come back.
    var destroys = true
    let work: @MainActor () async throws -> Void
}

/// A name asked for: a new one, or another for something that has one.
struct NameAsk {
    let title: String
    var was = ""
    let work: @MainActor (String) async throws -> Void
}

private struct Asking: ViewModifier {
    @Binding var ask: Ask?
    let failed: (String?) -> Void

    func body(content: Content) -> some View {
        content.alert(ask?.title ?? "", isPresented: Binding { ask != nil } set: { if !$0 { ask = nil } }, presenting: ask) { ask in
            Button(ask.yes, role: ask.destroys ? .destructive : nil) { attempt(failed) { try await ask.work() } }
            Button("Cancel", role: .cancel) {}
        } message: { Text(verbatim: $0.words) }
    }
}

private struct Naming: ViewModifier {
    @Binding var ask: NameAsk?
    let failed: (String?) -> Void
    @State private var name = ""

    func body(content: Content) -> some View {
        content
            .onChange(of: ask?.title) { name = ask?.was ?? "" }
            .alert(ask?.title ?? "", isPresented: Binding { ask != nil } set: { if !$0 { ask = nil } }, presenting: ask) { ask in
                TextField("Name", text: $name)
                Button("Save") {
                    let given = name.trimmingCharacters(in: .whitespacesAndNewlines)
                    if !given.isEmpty, given != ask.was { attempt(failed) { try await ask.work(given) } }
                }
                Button("Cancel", role: .cancel) {}
            }
    }
}

/// Runs `work`, and gives what went wrong, or none once it is done.
@MainActor func attempt(_ failed: @escaping (String?) -> Void, _ work: @escaping @MainActor () async throws -> Void) {
    Task {
        do {
            try await work()
            failed(nil)
        } catch { failed(error.localizedDescription) }
    }
}

extension View {
    /// Asks before `ask` is done; `failed` is given what went wrong, or none.
    func asks(_ ask: Binding<Ask?>, failed: @escaping (String?) -> Void) -> some View {
        modifier(Asking(ask: ask, failed: failed))
    }

    func names(_ ask: Binding<NameAsk?>, failed: @escaping (String?) -> Void) -> some View {
        modifier(Naming(ask: ask, failed: failed))
    }
}
