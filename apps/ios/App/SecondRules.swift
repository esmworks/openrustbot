import OrbKit
import SwiftUI

/// The steps of a bot that two people have to allow, and who could give the second yes. A rule added or removed is
/// sent at once.
struct SecondRulesSection: View {
    let api: Api
    let bot: String
    @State private var now: SecondRules?

    var body: some View {
        // In a stack while there is nothing to show: a view with nothing in it never reads.
        VStack(spacing: 0) {
            if let now {
                WrittenList(title: String(localized: "Steps that need two people"), about: about(now), none: String(localized: "No rules"),
                            prompt: String(localized: "Bash(git push *) or a tool name"), list: now.rules, monospaced: true) { rules in
                    self.now = try await api.setSecondRules(bot: bot, rules)
                }
            }
        }
        // Read quietly: a bot that is someone else's has none to show.
        .task { now = try? await api.secondRules(bot: bot) }
    }

    func about(_ now: SecondRules) -> String {
        let names = (now.approvers ?? []).map(\.name).joined(separator: ", ")
        return String(localized: "Each step these rules cover is asked even with full access, and the owner's yes alone does not let it through: another manager of the server must allow it too, on their day page. Written like the always-ask rules. While it has such rules, a bot with full access runs only on Claude.")
            + "\n\n" + (names.isEmpty ? String(localized: "Nobody else here could give the second yes: add an admin to the server first.") : String(localized: "The second yes can come from: \(names)"))
    }
}
