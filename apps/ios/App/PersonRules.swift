import OrbKit
import SwiftUI

/// What holds for all of the person's bots at once: the steps they take without asking, always ask about or never
/// take, and the addresses they mail without asking.
struct PersonRulesSection: View {
    let api: Api
    @State private var rules: PersonRules?
    @State private var mail: MailSettings?
    @State private var why: String?

    var body: some View {
        VStack(alignment: .leading, spacing: 20) {
            if let mail {
                WrittenList(
                    title: String(localized: "Mail without asking"),
                    about: String(localized: "Your bots send mail from your Gmail or Outlook to these addresses without asking first, so a routine's mail goes out while nobody watches. Write an address, or @domain for every address there. A mail with anyone else on it still asks."),
                    none: String(localized: "None yet: every mail asks first."),
                    prompt: String(localized: "name@example.com or @example.com"),
                    list: mail.recipients ?? [], keyboard: .emailAddress
                ) { list in
                    self.mail = try await api.setMailSettings(MailSettings(recipients: list.map { $0.lowercased() }))
                }
            }
            if let rules {
                list(String(localized: "Allowed on all your bots"),
                     String(localized: "Steps your bots that ask first take without a card, on top of each bot's own list."), rules.allow) {
                    PersonRules(allow: $0, ask: rules.ask, block: rules.block)
                }
                list(String(localized: "Always ask, on all your bots"),
                     String(localized: "Steps your bots that ask first always ask about, even when a bot's own list allows them."), rules.ask) {
                    PersonRules(allow: rules.allow, ask: $0, block: rules.block)
                }
                list(String(localized: "Never, on your bots that ask first"),
                     String(localized: "Steps your bots that ask first never take, refused without a card, before each bot's own lists. A bot with full access is not held by any list. Written like a bot's rules, e.g. Bash(git push) or WebFetch."), rules.block) {
                    PersonRules(allow: rules.allow, ask: rules.ask, block: $0)
                }
            }
            if let why { SettingsNote(text: why, failed: true) }
        }
        .task {
            attempt { why = $0 } _: {
                rules = try await api.personRules()
                mail = try await api.mailSettings()
            }
        }
    }

    func list(_ title: String, _ about: String, _ now: [String]?, _ with: @escaping ([String]) -> PersonRules) -> some View {
        WrittenList(title: title, about: about, none: String(localized: "No rules"),
                    prompt: String(localized: "Tool name or Bash(command)"), list: now ?? [], monospaced: true) {
            rules = try await api.setPersonRules(with($0))
        }
    }
}

/// A list the person writes line by line: each line can be removed, a new one is typed under them, and every change is
/// saved at once.
struct WrittenList: View {
    let title: String
    let about: String
    let none: String
    let prompt: String
    let list: [String]
    var keyboard: UIKeyboardType = .default
    var monospaced = false
    let save: @MainActor ([String]) async throws -> Void
    @State private var written = ""
    @State private var busy = false
    @State private var why: String?

    var body: some View {
        PageSection(title: title, footer: about) {
            if list.isEmpty {
                PageRow(label: none)
                RowDivider()
            }
            ForEach(list, id: \.self) { line in
                HStack(spacing: 12) {
                    Text(verbatim: line)
                        .font(.system(size: 16, design: monospaced ? .monospaced : .default))
                        .foregroundStyle(Palette.foreground).lineLimit(2)
                    Spacer(minLength: 8)
                    Button("Remove") { change(list.filter { $0 != line }) }
                        .font(.system(size: 16)).foregroundStyle(Palette.mutedText).disabled(busy)
                }
                .padding(.horizontal, 16)
                .frame(minHeight: 48)
                RowDivider()
            }
            HStack(spacing: 12) {
                TextField(prompt, text: $written)
                    .font(.system(size: 17)).textInputAutocapitalization(.never).autocorrectionDisabled()
                    .keyboardType(keyboard)
                    .onSubmit(add)
                Button("Add", action: add).disabled(busy || written.typed.isEmpty)
            }
            .padding(.horizontal, 16)
            .frame(minHeight: 52)
            if let why {
                RowDivider()
                ProblemLine(text: why).padding(.vertical, 10)
            }
        }
    }

    func add() {
        let line = written.typed
        guard !line.isEmpty else { return }
        guard !list.contains(line) else { written = ""; return }
        change(list + [line])
    }

    /// What was typed stays when the server refuses it.
    func change(_ now: [String]) {
        guard !busy else { return }
        busy = true
        Task {
            defer { busy = false }
            do {
                let adds = now.count > list.count
                try await save(now)
                if adds { written = "" }
                why = nil
            } catch { why = error.localizedDescription }
        }
    }
}
