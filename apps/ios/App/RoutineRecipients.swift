import OrbKit
import SwiftUI

/// The WhatsApp numbers a routine's runs may write to without a card. A routine that sends a report by itself has
/// nobody to press Send while it runs, so each message would wait as a draft; the person names here the numbers it
/// may write to on its own. The server keeps the list apart from the routine's settings, where no bot can change it,
/// so it is saved here and not with the routine.
struct RoutineRecipientsPage: View {
    let api: Api
    let routine: String

    @State private var kept: WhatsAppRecipients?
    @State private var links: [WhatsAppStatus] = []
    @State private var link = ""
    @State private var numbers: [String] = []
    @State private var busy = false
    @State private var problem: String?
    @State private var saved = false

    var given: [String] { numbers.map { $0.trimmingCharacters(in: .whitespaces) }.filter { !$0.isEmpty } }

    /// Other numbers, or the same ones from another account; the way a number is written is no change.
    var changed: Bool {
        guard let kept else { return false }
        let digits = { (list: [String]) in list.map { $0.filter(\.isNumber) } }
        return digits(given) != digits(kept.numbers ?? []) || (!given.isEmpty && link != (kept.link ?? ""))
    }

    var body: some View {
        Page(title: String(localized: "WhatsApp numbers")) {
            if kept != nil {
                PageSection(title: String(localized: "WhatsApp numbers it may write to by itself"),
                            footer: String(localized: "A run of this routine sends a WhatsApp message to these numbers at once, without waiting for you to press Send. Each is a person's number with its country code, not a group; at most \(RoutineSettings.recipientsMax). With none, every message waits for you as before.")) {
                    if links.count != 1 || !link.isEmpty && !links.contains(where: { $0.id == link }) {
                        WhatsAppPick(links: links, link: link) { link = $0 }
                        RowDivider()
                    }
                    ForEach(Array(numbers.enumerated()), id: \.offset) { i, _ in
                        HStack(spacing: 8) {
                            TextField("+90 532 123 45 67", text: number(i)).keyboardType(.phonePad).font(.system(size: 17))
                                .accessibilityLabel(Text("Number"))
                            Button { numbers.remove(at: i) } label: { Glyph.x.image(18).foregroundStyle(Palette.mutedText) }
                                .buttonStyle(.plain).accessibilityLabel(Text("Remove the number"))
                        }
                        .padding(.horizontal, 16).frame(minHeight: 52)
                        RowDivider()
                    }
                    if numbers.count < RoutineSettings.recipientsMax {
                        PageRow(label: String(localized: "Add a number"), symbol: .plus) { numbers.append("") }
                    }
                }
                .disabled(busy)
            } else if problem == nil {
                PageSection { PageRow(label: String(localized: "Reading…")) }
            }
            if let problem { ProblemLine(text: problem, comes: true) }
            if saved, !changed { SettingsNote(text: String(localized: "Saved."), failed: false) }
        }
        .toolbar {
            ToolbarItem(placement: .confirmationAction) { Button("Save") { save() }.disabled(!changed || busy) }
        }
        .task { await load() }
    }

    func number(_ i: Int) -> Binding<String> {
        Binding { numbers.indices.contains(i) ? numbers[i] : "" } set: { if numbers.indices.contains(i) { numbers[i] = $0 } }
    }

    func show(_ list: WhatsAppRecipients) {
        kept = list
        link = list.link.flatMap { $0.isEmpty ? nil : $0 } ?? (links.count == 1 ? links[0].id ?? "" : "")
        numbers = (list.numbers ?? []).map { "+\($0)" }
    }

    func load() async {
        do {
            links = (try? await api.whatsApp()) ?? []
            show(try await api.routineRecipients(routine))
        } catch {
            if !Task.isCancelled { problem = error.localizedDescription }
        }
    }

    func save() {
        if !given.isEmpty, link.isEmpty {
            problem = TriggerProblem.whatsAppAccount.words
            return
        }
        busy = true
        problem = nil
        Task {
            defer { busy = false }
            do {
                show(try await api.setRoutineRecipients(routine, given.isEmpty ? WhatsAppRecipients() : WhatsAppRecipients(link: link, numbers: given)))
                saved = true
            } catch {
                problem = error.localizedDescription
            }
        }
    }
}
