import OrbKit
import SwiftUI
import UIKit

/// A role in words.
func roleWords(_ role: Role) -> String {
    switch role {
    case .owner: String(localized: "Owner")
    case .admin: String(localized: "Admin")
    case .member: String(localized: "Member")
    case .unknown(let other): other
    }
}

/// The app on this phone, what the bots start by themselves and, for those who look after the server, the
/// server's clock.
struct GeneralSettings: View {
    @AppStorage(ChatView.suggestsKey) private var suggestsNext = false
    @AppStorage(Pace.key) private var pace = Pace.normal
    let api: Api
    let manages: Bool
    let owner: Bool
    /// Where the server is reached, for what is told to post to it.
    let address: String?
    let bots: [Bot]

    var body: some View {
        PageSection(
            title: String(localized: "Language"),
            footer: String(localized: "The app speaks the phone's language; another one can be chosen for it in the phone's settings.")
        ) {
            PageRow(label: String(localized: "Open the phone's settings"), symbol: .externalLink) {
                if let url = URL(string: UIApplication.openSettingsURLString) { UIApplication.shared.open(url) }
            }
        }
        ProactivitySection(api: api)
        PageSection(footer: String(localized: "After a bot answers, a small model writes what you are likely to send next; it shows over the message field and a tap puts it there. It is never sent by itself, and each one is a short model call counted in the bot’s usage.")) {
            ToggleRow(label: String(localized: "Suggest my next message"), isOn: $suggestsNext)
        }
        PageSection(footer: String(localized: "How fast a reply is read when you press its speaker.")) {
            MenuRow(label: String(localized: "Reading aloud"), value: pace.name) {
                ForEach(Pace.allCases, id: \.self) { p in MenuChoice(title: p.name, picked: p == pace) { pace = p } }
            }
        }
        LockSection()
        PersonRulesSection(api: api)
        if manages {
            TimeZoneCard(api: api)
            MailRelaySection(api: api, address: address, bots: bots)
        }
        if owner {
            LeafbotImportSection(api: api)
        }
    }
}
