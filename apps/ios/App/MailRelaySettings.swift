import OrbKit
import SwiftUI

/// The domain the bots' own mail addresses are under, and the secret the relay that takes its mail signs in with; for
/// those who look after the server.
struct MailRelaySection: View {
    let api: Api
    /// Where the relay reaches the server.
    let address: String?
    let bots: [Bot]
    @State private var relay: MailRelay?
    @State private var domain = ""
    @State private var made: MailSecret?
    @State private var why: String?
    @State private var ask: Ask?

    var body: some View {
        // A server from before it shows nothing.
        VStack(alignment: .leading, spacing: 6) {
            if let relay {
                PageSection(
                    title: String(localized: "Bot mail addresses"),
                    footer: String(localized: "Bots get addresses under a domain of yours. A relay that receives the domain's mail (such as a Cloudflare email worker) posts each message to this server with the secret; mail for a name no bot has is dropped.")
                ) {
                    HStack(spacing: 12) {
                        TextField("bots.example.com", text: $domain)
                            .font(.system(size: 17)).textInputAutocapitalization(.never).autocorrectionDisabled().keyboardType(.URL)
                        Button("Save") { change { self.relay = try await api.setMailDomain(domain.typed) } }.disabled(domain.typed == relay.domain)
                    }
                    .padding(.horizontal, 16)
                    .frame(minHeight: 52)
                    RowDivider()
                    PageRow(label: String(localized: "Relay secret"), value: relay.hasSecret ? String(localized: "Make a new one") : String(localized: "mail.make", defaultValue: "Make"),
                            detail: relay.hasSecret ? String(localized: "Set. Making a new one stops the old one at once.") : String(localized: "Not made yet: no mail is taken.")) {
                        if relay.hasSecret {
                            ask = Ask(title: String(localized: "Make a new one"), words: String(localized: "Set. Making a new one stops the old one at once."),
                                      yes: String(localized: "Make a new one"), work: make)
                        } else {
                            change(make)
                        }
                    }
                    if let made {
                        RowDivider()
                        Shown(text: made.secret)
                        SettingsNote(text: String(localized: "Shown only now: give it to the relay as Authorization: Bearer <secret>.")).padding(.bottom, 10)
                        if let address {
                            RowDivider()
                            Shown(text: address + made.path)
                            SettingsNote(text: String(localized: "The relay posts each raw message here, adding ?to=<recipient>.")).padding(.bottom, 10)
                        }
                    }
                    ForEach(relay.names ?? [], id: \.name) { n in
                        RowDivider()
                        PageRow(label: "\(n.name)@\(relay.domain)", detail: bots.first { $0.id == n.bot }?.name)
                    }
                }
                if let why { SettingsNote(text: why, failed: true) }
            }
        }
        .task {
            relay = try? await api.mailRelay()
            domain = relay?.domain ?? ""
        }
        .asks($ask) { why = $0 }
    }

    func make() async throws {
        made = try await api.newMailSecret()
        relay = try await api.mailRelay()
    }

    func change(_ work: @escaping @MainActor () async throws -> Void) { attempt({ why = $0 }, work) }
}

/// The bot's own mail address, whose mail waits in its inbox; shown where the server has a domain for them.
struct BotMailSection: View {
    let api: Api
    let bot: String
    @State private var mailbox: BotMailbox?
    @State private var name = ""
    @State private var why: String?

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            if let mailbox, let domain = mailbox.domain {
                PageSection(title: String(localized: "Mail address"),
                            footer: String(localized: "Mail to this address waits in the bot's inbox for it to read; it starts nothing on its own. A name once given stays this bot's.")) {
                    if let address = mailbox.address {
                        PageRow(label: address, value: mailbox.unread > 0 ? String(localized: "\(Int(mailbox.unread)) unread") : nil)
                        RowDivider()
                    }
                    HStack(spacing: 8) {
                        TextField(String(localized: "mail.name", defaultValue: "name"), text: $name)
                            .font(.system(size: 17)).textInputAutocapitalization(.never).autocorrectionDisabled()
                        Text(verbatim: "@\(domain)").font(.system(size: 17)).foregroundStyle(Palette.mutedText).lineLimit(1).minimumScaleFactor(0.6)
                        Button("Save") {
                            attempt({ why = $0 }) {
                                self.mailbox = try await api.setMailName(bot: bot, name.typed)
                            }
                        }
                        .disabled(name.typed.isEmpty || name.typed == mailbox.name)
                    }
                    .padding(.horizontal, 16)
                    .frame(minHeight: 52)
                }
                if let why { SettingsNote(text: why, failed: true) }
            }
        }
        .task {
            mailbox = try? await api.mailbox(bot: bot)
            name = mailbox?.name ?? ""
        }
    }
}
