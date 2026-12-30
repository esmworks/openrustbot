import CoreImage.CIFilterBuiltins
import OrbKit
import SwiftUI

/// The person's WhatsApp accounts, linked as devices of theirs. A link waits for its code to be used on the phone that
/// holds the account, and the code changes, so the page asks the server again while one waits.
struct WhatsAppSettings: View {
    let api: Api
    let open: (MainView.Route) -> Void
    @State private var links: [WhatsAppStatus]?
    @State private var drafts: [WhatsAppDraft] = []
    @State private var phone = ""
    @State private var busy = false
    @State private var problem: String?
    @State private var ask: Ask?

    /// Something is on its way: a code waits to be used, or a device connects.
    var moving: Bool { links?.contains { $0.state == .linking || $0.state == .connecting } == true }

    var body: some View {
        SettingsNote(text: String(localized: "Link a WhatsApp account to this server as a linked device, as WhatsApp Web is: your own number, the firm's line; at most five accounts. Open an account to choose what bots read. Nothing goes from an account unless you send it; the one exception is the answers of a routine you let answer the chat that started it."))
        if let problem { VaultProblem(text: problem) }
        if let links {
            if !drafts.isEmpty { waiting(links) }
            ForEach(links, id: \.id) { account($0) }
            if !links.contains(where: { $0.state == .linking }) { adding(first: links.isEmpty) }
        } else if problem == nil {
            ProgressView().frame(maxWidth: .infinity, minHeight: 52)
        }
        SettingsNote(text: String(localized: "WhatsApp is linked as an unofficial linked device. There is a small risk of the account being restricted; a separate number keeps your own chats out of it."))
            .task { await load() }
            .task(id: moving) {
                while moving, !Task.isCancelled {
                    try? await Task.sleep(for: .seconds(2))
                    if !busy, !Task.isCancelled { await load() }
                }
            }
            .asks($ask) { problem = $0 }
    }

    /// The messages bots wrote, first on the page: they wait for the person, the rest does not.
    func waiting(_ links: [WhatsAppStatus]) -> some View {
        PageSection(
            title: String(localized: "Messages waiting to be sent"),
            footer: String(localized: "What bots wrote while nobody read their chat. It goes out from your account, as written here, only when you press Send. Once sent, the chat is read, so bots see the answer, unless you set it aside.")
        ) {
            ForEach(Array(drafts.enumerated()), id: \.element.id) { i, draft in
                if i > 0 { RowDivider() }
                VStack(alignment: .leading, spacing: 8) {
                    Text("To \(draft.recipient)").font(.system(size: 17, weight: .medium)).foregroundStyle(Palette.foreground)
                    Text("From \(links.first { $0.id == draft.link }?.account ?? ""), written by \(draft.bot ?? "")")
                        .font(.system(size: 15)).foregroundStyle(Palette.mutedText)
                    Text(verbatim: draft.text).font(.system(size: 17)).foregroundStyle(Palette.foreground).textSelection(.enabled)
                    if let why = draft.error {
                        Text("It did not go last time: \(why)").font(.system(size: 15)).foregroundStyle(Palette.destructive)
                    }
                    HStack(spacing: 12) {
                        Button("Send") { run { try await api.sendWhatsAppDraft(draft.id) } }.buttonStyle(SoftButton())
                        Button("Delete") { run { try await api.dropWhatsAppDraft(draft.id) } }.buttonStyle(GhostButton())
                    }
                    .disabled(busy)
                }
                .padding(16)
                .frame(maxWidth: .infinity, alignment: .leading)
            }
        }
    }

    func account(_ link: WhatsAppStatus) -> some View {
        PageSection(title: link.account) {
            PageRow(label: link.stateWords, symbol: link.state == .connected ? .check : nil)
            if link.state == .linking {
                RowDivider()
                code(link)
            }
            // What a new account reads is asked once there is an account to read.
            if let id = link.id, link.state != .linking || link.number != nil {
                RowDivider()
                PageRow(label: String(localized: "What bots read"), value: (link.reads ?? .none).words) { open(.whatsApp(id)) }
            }
            if link.state != .linking, link.state != .connected {
                RowDivider()
                PageRow(label: String(localized: "Link again"), symbol: .rotateCw) { run { try await api.linkWhatsApp(again: link.id, phone: typedPhone) } }
            }
            RowDivider()
            PageRow(label: String(localized: "Unlink"), symbol: .trash, destructive: true) {
                guard let id = link.id else { return }
                ask = Ask(
                    title: String(localized: "Unlink \(link.account)?"),
                    words: String(localized: "The device leaves the phone's Linked devices, its keys are deleted from the server, and so are the messages kept from it."),
                    yes: String(localized: "Unlink")
                ) {
                    try await api.unlinkWhatsApp(id)
                    await load()
                }
            }
        }
    }

    /// The code to type comes first: the account is usually on this same phone, which cannot scan its own screen.
    func code(_ link: WhatsAppStatus) -> some View {
        VStack(alignment: .leading, spacing: 12) {
            Text("On the phone of the account to link, open WhatsApp → Settings → Linked devices → Link a device and scan this code. The code renews itself; linking must finish within 5 minutes.")
                .font(.system(size: 15)).foregroundStyle(Palette.mutedText)
            if let typed = link.pairCode {
                Text("Or tap “Link with phone number instead” there and type this code: \(typed.count == 8 ? "\(typed.prefix(4))-\(typed.suffix(4))" : typed)")
                    .font(.system(size: 17, weight: .medium)).foregroundStyle(Palette.foreground).textSelection(.enabled)
                Button("Copy") { UIPasteboard.general.string = typed }.buttonStyle(SoftButton())
            }
            if let words = link.qr, let picture = QrPicture.of(words) {
                Image(decorative: picture, scale: 1).interpolation(.none).resizable().scaledToFit()
                    .frame(maxWidth: 240)
                    .padding(12)
                    .background(.white, in: .rect(cornerRadius: 12))
                    .frame(maxWidth: .infinity)
            } else {
                Text("Getting the QR code…").font(.system(size: 15)).foregroundStyle(Palette.mutedText)
            }
        }
        .padding(16)
    }

    func adding(first: Bool) -> some View {
        PageSection(
            title: first ? nil : String(localized: "Link another account"),
            footer: String(localized: "With the country code. Given, a pairing code is shown too, to type on the phone instead of scanning.")
        ) {
            VaultFieldRow(label: String(localized: "Number (optional)"), text: $phone, placeholder: "+90 532 123 45 67", keyboard: .phonePad)
            RowDivider()
            PageRow(label: String(localized: "Show the QR code"), symbol: .link2) {
                guard !busy else { return }
                run { try await api.linkWhatsApp(phone: typedPhone); phone = "" }
            }
        }
    }

    var typedPhone: String? { phone.typedOrNone }

    func run(_ work: @escaping @MainActor () async throws -> Void) {
        busy = true
        Task {
            defer { busy = false }
            do {
                try await work()
                problem = nil
                await load()
            } catch { problem = error.localizedDescription }
        }
    }

    func load() async {
        do {
            async let waiting = api.whatsAppDrafts()
            links = try await api.whatsApp()
            drafts = try await waiting
        } catch { problem = error.localizedDescription }
    }
}

/// What bots read of one account: the account's rule, and the chats that go by another.
struct WhatsAppReading: View {
    let api: Api
    let link: String
    @State private var reads: WhatsAppReads?
    @State private var chats: [WhatsAppChat]?
    @State private var find = ""
    @State private var number = ""
    @State private var problem: String?

    var body: some View {
        Page(title: String(localized: "What bots read")) {
            if let problem { VaultProblem(text: problem) }
            if let reads {
                PageSection(footer: hint(reads)) {
                    MenuRow(label: String(localized: "What bots read"), value: reads.words) {
                        ForEach([WhatsAppReads.none, .all, .chosen], id: \.words) { choice in
                            MenuChoice(title: choice.words, picked: reads == choice) {
                                change { try await api.setWhatsAppReads(link: link, choice); self.reads = choice }
                            }
                        }
                    }
                    // Under a rule this app does not know, which one a number would set is not known either.
                    if reads == .all || reads == .chosen {
                        RowDivider()
                        VaultFieldRow(label: String(localized: "A number"), text: $number, placeholder: "+90 532 123 45 67", keyboard: .phonePad)
                        RowDivider()
                        PageRow(label: reads == .all ? String(localized: "Set aside") : String(localized: "Read it"), symbol: .plus) {
                            guard let typed = number.typedOrNone else { return }
                            number = ""
                            set(typed, reads == .all ? .skip : .read)
                        }
                    }
                }
                list(reads)
            } else if problem == nil {
                ProgressView().frame(maxWidth: .infinity, minHeight: 52)
            }
        }
        .searchable(text: $find, prompt: Text("A name or a number"))
        .task(id: find) {
            // Waits for the typing to rest, so each letter is not a search of its own.
            if !find.isEmpty { try? await Task.sleep(for: .milliseconds(300)) }
            if !Task.isCancelled { await load() }
        }
    }

    func list(_ reads: WhatsAppReads) -> some View {
        PageSection(
            title: String(localized: "Chats"),
            footer: String(localized: "Routines can start from a chat read here, and bots can read it with their WhatsApp tools. Group names come from WhatsApp when the account connects, so Refresh does not change them.")
        ) {
            if let chats {
                if chats.isEmpty { PageRow(label: String(localized: "No chats yet. Chats appear as people write; the account's groups appear once it connects.")) }
                ForEach(Array(chats.enumerated()), id: \.element.chat) { i, chat in
                    if i > 0 { RowDivider() }
                    HStack(spacing: 8) {
                        PageRow(label: chat.shownName, detail: [chat.group == true ? String(localized: "Group") : whatsAppNumber(chat.chat), state(chat)].joined(separator: " · "))
                        if reads != .none {
                            let (words, rule) = press(chat, reads)
                            Button(words) { set(chat.chat, rule) }.buttonStyle(GhostButton()).padding(.trailing, 8)
                        }
                    }
                }
            } else {
                ProgressView().frame(maxWidth: .infinity, minHeight: 52)
            }
        }
    }

    func hint(_ reads: WhatsAppReads) -> String {
        switch reads {
        case .none: String(localized: "Nothing of this account is read or kept.")
        case .all: String(localized: "Every chat and group is read and kept for 30 days, but those you set aside.")
        case .chosen: String(localized: "Only the chats and groups you choose are read. Who writes is listed here by name, without their words, so you can choose them.")
        case .unknown: String(localized: "Update the app to see or change what bots read from this account.")
        }
    }

    func state(_ chat: WhatsAppChat) -> String {
        if chat.read { return String(localized: "whatsapp.read", defaultValue: "Read") }
        return chat.rule == .skip ? String(localized: "whatsapp.aside", defaultValue: "Set aside") : String(localized: "Not read")
    }

    /// What a press makes of a chat: one that is read stops being read (set aside when the account reads every chat),
    /// one set aside comes back, any other is read.
    func press(_ chat: WhatsAppChat, _ reads: WhatsAppReads) -> (String, WhatsAppRule?) {
        if chat.read { return (String(localized: "Stop reading"), reads == .all ? .skip : nil) }
        if chat.rule == .skip { return (String(localized: "Undo"), nil) }
        return (String(localized: "whatsapp.start", defaultValue: "Read"), .read)
    }

    func set(_ chat: String, _ rule: WhatsAppRule?) {
        change { try await api.setWhatsAppChat(link: link, chat: chat, rule: rule) }
    }

    func change(_ work: @escaping @MainActor () async throws -> Void) {
        attempt({ problem = $0 }) {
            try await work()
            chats = try await api.whatsAppChats(link: link, find: find.typed)
        }
    }

    func load() async {
        do {
            if reads == nil { reads = try await api.whatsApp().first { $0.id == link }?.reads ?? WhatsAppReads.none }
            chats = try await api.whatsAppChats(link: link, find: find.typed)
            problem = nil
        } catch is CancellationError {
        } catch { if !Task.isCancelled { problem = error.localizedDescription } }
    }
}

/// A chat's number as people write it; a group's own id stays as it is.
func whatsAppNumber(_ chat: String) -> String { chat.contains("@") ? chat : "+\(chat)" }

extension WhatsAppChat {
    var shownName: String {
        name?.typedOrNone ?? (group == true ? String(localized: "Unnamed group") : whatsAppNumber(chat))
    }
}

extension WhatsAppDraft {
    var recipient: String { chatName.map { "\($0) (\(whatsAppNumber(chat)))" } ?? whatsAppNumber(chat) }
}

extension WhatsAppReads {
    var words: String {
        switch self {
        case .none: String(localized: "whatsapp.nothing", defaultValue: "Nothing")
        case .all: String(localized: "Every chat but those set aside")
        case .chosen: String(localized: "Only the chats I choose")
        case .unknown: String(localized: "A choice this app does not know")
        }
    }
}

extension WhatsAppStatus {
    /// The account as the person knows it.
    var account: String {
        guard let number else { return String(localized: "New account") }
        return name.map { "+\(number) (\($0))" } ?? "+\(number)"
    }

    var stateWords: String {
        switch state {
        case .off: String(localized: "whatsapp.off", defaultValue: "Not linked")
        case .linking: String(localized: "Waiting for the QR code to be scanned")
        case .connecting: String(localized: "Connecting…")
        case .connected: String(localized: "whatsapp.linked", defaultValue: "Linked")
        case .error: error.map(why) ?? String(localized: "The link stopped")
        case .unknown: String(localized: "In a state this app does not know; update the app")
        }
    }

    private func why(_ error: String) -> String {
        switch error {
        case "expired": String(localized: "The QR code was not scanned in time. Link again to get a new code.")
        case "loggedOut": String(localized: "WhatsApp removed this device. Link again and scan the QR code.")
        case "unreachable": String(localized: "WhatsApp could not be reached. Check the internet connection and try again.")
        case "banned": String(localized: "WhatsApp restricted this account for a while. Check the account in the WhatsApp app.")
        case "outdated": String(localized: "WhatsApp no longer accepts this version of OpenRustBot. Update OpenRustBot, then link again.")
        case "replaced": String(localized: "The account was opened in another place, so the link stopped. Link again to use it here.")
        case "otherAccount": String(localized: "The phone linked another WhatsApp account than this link's, so it was taken off again. To use that account, add it as a new link.")
        default: String(localized: "The link stopped: \(error)")
        }
    }
}

/// Words drawn as a QR code, one pixel a module; the view that shows it keeps the edges hard.
enum QrPicture {
    static func of(_ words: String) -> CGImage? {
        let filter = CIFilter.qrCodeGenerator()
        filter.message = Data(words.utf8)
        filter.correctionLevel = "L"
        guard let drawn = filter.outputImage else { return nil }
        return CIContext().createCGImage(drawn, from: drawn.extent)
    }
}
