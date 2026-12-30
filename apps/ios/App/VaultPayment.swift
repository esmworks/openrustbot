import OrbKit
import SwiftUI

/// Payment cards a bot can fill into a checkout on a site the person allows. It never sees the number or the security
/// code: the server types them.
struct VaultPaymentSection: View {
    let api: Api
    @State private var cards: [PaymentCard]?
    @State private var problem: String?
    @State private var editing: PaymentCard?
    @State private var adding = false
    @State private var ask: Ask?

    var body: some View {
        VaultCard(
            title: String(localized: "Payment cards"),
            about: String(localized: "A bot can fill a card into a checkout form on a site you allow, asking you the first time on each site. It never sees the number or the security code: the server types them and hides them from what the bot reads."),
            none: String(localized: "No payment cards in the vault."),
            add: String(localized: "Add card"),
            items: cards, id: \.id, problem: problem, adding: { adding = true }
        ) { card in
            VaultItemRow(label: card.shownName, detail: detail(card), open: { editing = card }, remove: { remove(card) })
            if let declined = card.problem { refused(card, declined) }
        }
        .task { await load() }
        .sheet(isPresented: $adding) { VaultPaymentForm(api: api, editing: nil) { await load() } }
        .sheet(item: $editing) { VaultPaymentForm(api: api, editing: $0) { await load() } }
        .asks($ask) { problem = $0 }
    }

    /// What a site said of the card, kept until the person dismisses it.
    func refused(_ card: PaymentCard, _ what: CardProblem) -> some View {
        HStack(spacing: 8) {
            Text(verbatim: words(what))
                .font(.system(size: 15)).foregroundStyle(Palette.destructive)
                .frame(maxWidth: .infinity, alignment: .leading)
            Button("Dismiss") { attempt({ problem = $0 }) { try await dismiss(card) } }
                .buttonStyle(GhostButton())
        }
        .padding(.leading, 16).padding(.trailing, 8).padding(.bottom, 8)
    }

    func words(_ what: CardProblem) -> String {
        switch what.reason {
        case .expired: String(localized: "\(what.site) said this card is out of date")
        case .details: String(localized: "\(what.site) said a detail of this card is wrong")
        default: String(localized: "\(what.site) declined this card")
        }
    }

    func detail(_ card: PaymentCard) -> String {
        let expires = String(localized: "expires \(card.month)/\(card.year)")
        return [expires, card.holder, card.hasCvc ? nil : String(localized: "no security code"), vaultUsed(card.lastUsedAt), card.note]
            .compactMap { $0?.vaultNonEmpty }.joined(separator: " · ")
    }

    func load() async {
        do {
            cards = try await api.vaultCards()
            problem = nil
        } catch { problem = error.localizedDescription }
    }

    func dismiss(_ card: PaymentCard) async throws {
        try await api.saveVaultCard(NewPaymentCard(
            id: card.id, label: card.label, expMonth: card.expMonth, expYear: card.expYear, note: card.note, clearProblem: true
        ))
        await load()
    }

    func remove(_ card: PaymentCard) {
        ask = Ask(
            title: String(localized: "Remove card"),
            words: String(localized: "Delete \(card.shownName) from the vault?"),
            yes: String(localized: "Remove")
        ) {
            try await api.deleteVaultCard(card.id)
            await load()
        }
    }
}

extension PaymentCard: @retroactive Identifiable {
    /// Its name, brand and last four digits, which is all the server ever gives back of the number.
    var shownName: String {
        let brand = switch brand {
        case .visa: "Visa"
        case .mastercard: "Mastercard"
        case .amex: "American Express"
        case .troy: "Troy"
        case .discover: "Discover"
        default: String(localized: "Card")
        }
        let number = "\(brand) •••• \(last4)"
        return label.isEmpty ? number : "\(label) · \(number)"
    }

    var month: String { String(format: "%02d", expMonth) }
    var year: String { String(format: "%02d", expYear % 100) }
    var expiry: String { "\(month)/\(year)" }
}

private struct VaultPaymentForm: View {
    let api: Api
    let editing: PaymentCard?
    let saved: () async -> Void
    @State private var number = ""
    @State private var expiry: String
    @State private var cvc = ""
    @State private var removeCvc = false
    @State private var holder: String
    @State private var label: String
    @State private var note: String
    @State private var forget: Set<String> = []

    init(api: Api, editing: PaymentCard?, saved: @escaping () async -> Void) {
        self.api = api
        self.editing = editing
        self.saved = saved
        _expiry = State(initialValue: editing?.expiry ?? "")
        _holder = State(initialValue: editing?.holder ?? "")
        _label = State(initialValue: editing?.label ?? "")
        _note = State(initialValue: editing?.note ?? "")
    }

    var keepsCvc: Bool { editing?.hasCvc == true }

    var body: some View {
        VaultForm(
            title: editing == nil ? String(localized: "Add card") : String(localized: "Change"),
            ready: !expiry.typed.isEmpty && (editing != nil || !number.typed.isEmpty),
            work: save
        ) {
            PageSection(footer: String(localized: "Without a saved security code, the bot leaves that field to you.")) {
                if let editing {
                    PageRow(label: editing.shownName)
                } else {
                    VaultFieldRow(label: String(localized: "Card number"), text: $number, keyboard: .numberPad, content: .creditCardNumber)
                }
                RowDivider()
                VaultFieldRow(label: String(localized: "Expiry (MM/YY)"), text: $expiry, keyboard: .numbersAndPunctuation, content: .creditCardExpiration)
                RowDivider()
                VaultFieldRow(
                    label: keepsCvc ? String(localized: "Security code (leave empty to keep the one saved)") : String(localized: "Security code (optional)"),
                    text: $cvc, secure: true, keyboard: .numberPad, content: .creditCardSecurityCode
                )
                if keepsCvc {
                    RowDivider()
                    ToggleRow(label: String(localized: "Remove the security code"), isOn: $removeCvc)
                }
            }
            PageSection {
                VaultFieldRow(label: String(localized: "Name on card (optional)"), text: $holder, capital: .words, content: .creditCardName)
                RowDivider()
                VaultFieldRow(label: String(localized: "Name (optional, e.g. Work card)"), text: $label, capital: .sentences)
                RowDivider()
                VaultFieldRow(label: String(localized: "When to use it (optional)"), text: $note, capital: .sentences)
            }
            VaultSites(sites: editing?.sites ?? [], forget: $forget)
        }
    }

    func save() async throws {
        guard let (month, year) = cardExpiry(expiry) else {
            throw Said(String(localized: "Write the expiry as MM/YY."))
        }
        try await api.saveVaultCard(NewPaymentCard(
            id: editing?.id, label: label.typed, number: number.typed, expMonth: month, expYear: year, cvc: cvc.typedOrNone,
            removeCvc: removeCvc, holder: holder.typed, note: note.typedOrNone, forgetSites: Array(forget)
        ))
        await saved()
    }
}

/// Something the app itself tells the person instead of asking the server.
struct Said: LocalizedError {
    let errorDescription: String?

    init(_ words: String) { errorDescription = words }
}
