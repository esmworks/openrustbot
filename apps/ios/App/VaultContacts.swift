import OrbKit
import SwiftUI

/// The person's names, addresses and phone numbers that a bot can fill into a form on a site they allow.
struct VaultContactsSection: View {
    let api: Api
    @State private var contacts: [ContactDetails]?
    @State private var problem: String?
    @State private var editing: ContactDetails?
    @State private var adding = false
    @State private var ask: Ask?

    var body: some View {
        VaultCard(
            title: String(localized: "Contact details"),
            about: String(localized: "A bot can fill your name, email, phone and address into a form (a delivery address, a sign-up), asking you the first time on each site. They are kept encrypted on the server; once filled, the bot sees them on the page."),
            none: String(localized: "No contact details in the vault."),
            add: String(localized: "Add contact details"),
            items: contacts, id: \.id, problem: problem, adding: { adding = true }
        ) { contact in
            VaultItemRow(label: contact.shownName, detail: detail(contact), open: { editing = contact }, remove: { remove(contact) })
        }
        .task { await load() }
        .sheet(isPresented: $adding) { VaultContactForm(api: api, editing: nil) { await load() } }
        .sheet(item: $editing) { VaultContactForm(api: api, editing: $0) { await load() } }
        .asks($ask) { problem = $0 }
    }

    func detail(_ contact: ContactDetails) -> String? {
        let parts = contact.parts
        let place = [parts.city, parts.country].compactMap { $0?.vaultNonEmpty }.joined(separator: ", ")
        return [parts.emails?.first, parts.phones?.first, place, vaultUsed(contact.lastUsedAt), contact.note]
            .compactMap { $0?.vaultNonEmpty }.joined(separator: " · ").vaultNonEmpty
    }

    func load() async {
        do {
            contacts = try await api.vaultContacts()
            problem = nil
        } catch { problem = error.localizedDescription }
    }

    func remove(_ contact: ContactDetails) {
        ask = Ask(
            title: String(localized: "Remove contact details"),
            words: String(localized: "Delete \(contact.shownName) from the vault?"),
            yes: String(localized: "Remove")
        ) {
            try await api.deleteVaultContact(contact.id)
            await load()
        }
    }
}

extension ContactDetails: @retroactive Identifiable {
    /// What it goes by: the person's own name for it, or whose details they are.
    var shownName: String {
        let person = [parts.givenName, parts.familyName].compactMap { $0?.vaultNonEmpty }.joined(separator: " ")
        return label.vaultNonEmpty ?? person.vaultNonEmpty ?? String(localized: "Unnamed")
    }
}

private struct VaultContactForm: View {
    let api: Api
    let editing: ContactDetails?
    let saved: () async -> Void
    @State private var label: String
    @State private var parts: ContactParts
    @State private var emails: String
    @State private var phones: String
    @State private var note: String
    @State private var forget: Set<String> = []

    init(api: Api, editing: ContactDetails?, saved: @escaping () async -> Void) {
        self.api = api
        self.editing = editing
        self.saved = saved
        let parts = editing?.parts ?? ContactParts()
        _label = State(initialValue: editing?.label ?? "")
        _parts = State(initialValue: parts)
        _emails = State(initialValue: (parts.emails ?? []).joined(separator: ", "))
        _phones = State(initialValue: (parts.phones ?? []).joined(separator: ", "))
        _note = State(initialValue: editing?.note ?? "")
    }

    var body: some View {
        VaultForm(title: String(localized: "Contact details"), work: save) {
            PageSection {
                VaultFieldRow(label: String(localized: "Name (optional, e.g. Home, Work)"), text: $label, capital: .sentences)
            }
            PageSection {
                VaultFieldRow(label: String(localized: "First name"), text: part(\.givenName), capital: .words, content: .givenName)
                RowDivider()
                VaultFieldRow(label: String(localized: "Last name"), text: part(\.familyName), capital: .words, content: .familyName)
                RowDivider()
                VaultFieldRow(label: String(localized: "Email addresses (main first, separated by commas)"), text: $emails, keyboard: .emailAddress)
                RowDivider()
                VaultFieldRow(label: String(localized: "Phone numbers (main first, separated by commas)"), text: $phones, keyboard: .numbersAndPunctuation)
                RowDivider()
                VaultFieldRow(label: String(localized: "Company (optional)"), text: part(\.organization), capital: .words, content: .organizationName)
            }
            PageSection {
                VaultFieldRow(label: String(localized: "Address"), text: part(\.address1), capital: .words, content: .streetAddressLine1)
                RowDivider()
                VaultFieldRow(label: String(localized: "Apartment, suite, floor"), text: part(\.address2), capital: .words, content: .streetAddressLine2)
                RowDivider()
                VaultFieldRow(label: String(localized: "City"), text: part(\.city), capital: .words, content: .addressCity)
                RowDivider()
                VaultFieldRow(label: String(localized: "State / province"), text: part(\.region), capital: .words, content: .addressState)
                RowDivider()
                VaultFieldRow(label: String(localized: "Postal code"), text: part(\.postalCode), keyboard: .numbersAndPunctuation, content: .postalCode)
                RowDivider()
                VaultFieldRow(label: String(localized: "Country"), text: part(\.country), capital: .words, content: .countryName)
            }
            PageSection {
                VaultFieldRow(label: String(localized: "Note (optional)"), text: $note, capital: .sentences)
            }
            VaultSites(sites: editing?.sites ?? [], forget: $forget)
        }
    }

    func part(_ path: WritableKeyPath<ContactParts, String?>) -> Binding<String> {
        Binding { parts[keyPath: path] ?? "" } set: { parts[keyPath: path] = $0 }
    }

    func save() async throws {
        var sent = parts
        for path in [\ContactParts.givenName, \.familyName, \.organization, \.address1, \.address2, \.city, \.region, \.postalCode, \.country] {
            sent[keyPath: path] = sent[keyPath: path]?.typed
        }
        sent.emails = severalTyped(emails)
        sent.phones = severalTyped(phones)
        try await api.saveVaultContact(NewContactDetails(
            id: editing?.id, label: label.typed, parts: sent, note: note.typedOrNone, forgetSites: Array(forget)
        ))
        await saved()
    }
}
