import OrbKit
import SwiftUI
import UIKit

/// Who the person is to their bots: their name, how the bots address them and what they wrote about themselves.
struct ProfileSettings: View {
    let api: Api
    /// The person's role on the server, when the server has said.
    let role: Role?
    @State private var loaded: MyProfile?
    @State private var name = ""
    @State private var addressAs = ""
    @State private var occupation = ""
    @State private var about = ""
    @State private var problem: String?
    @State private var busy = false
    @State private var saved = Saved.nothing

    var body: some View {
        Group {
            if let loaded {
                PageSection(title: String(localized: "You")) {
                    SettingsFieldRow(label: String(localized: "Name"), text: $name)
                    if let email = loaded.email {
                        RowDivider()
                        PageRow(label: String(localized: "Email"), value: email)
                    }
                    if let role {
                        RowDivider()
                        PageRow(label: String(localized: "Role"), value: roleWords(role))
                    }
                }
                PageSection(title: String(localized: "What your bots know about you"),
                            footer: String(localized: "Every bot reads this before it answers you.")) {
                    SettingsFieldRow(label: String(localized: "How the bots address you"), text: $addressAs)
                    RowDivider()
                    SettingsFieldRow(label: String(localized: "What you do"), text: $occupation)
                    RowDivider()
                    VStack(alignment: .leading, spacing: 4) {
                        Text("About you").font(.system(size: 15, weight: .medium)).foregroundStyle(Palette.mutedText)
                        TextField("", text: $about, axis: .vertical)
                            .lineLimit(3...10)
                            .font(.system(size: 17))
                            .foregroundStyle(Palette.foreground)
                    }
                    .padding(.horizontal, 16)
                    .padding(.vertical, 10)
                    .frame(maxWidth: .infinity, alignment: .leading)
                }
                SaveButton(busy: busy) { Task { await save() } }
                switch saved {
                case .nothing: EmptyView()
                case .done: SettingsNote(text: String(localized: "Saved."))
                case .failed(let why): SettingsNote(text: why, failed: true)
                }
            } else if let problem {
                SettingsNote(text: problem, failed: true)
            } else {
                ProgressView().frame(maxWidth: .infinity, minHeight: 52)
            }
        }
        .task {
            do { fill(try await api.profile()) } catch { problem = error.localizedDescription }
        }
    }

    func fill(_ p: MyProfile) {
        loaded = p
        name = p.name
        addressAs = p.profile?.addressAs ?? ""
        occupation = p.profile?.occupation ?? ""
        about = p.profile?.about ?? ""
    }

    func save() async {
        let typed = name.trimmingCharacters(in: .whitespaces)
        guard !typed.isEmpty else {
            saved = .failed(String(localized: "Write your name."))
            return
        }
        busy = true
        saved = .nothing
        defer { busy = false }
        // What the phone does not show, such as what the person uses their bots for, goes back as it was.
        var profile = loaded?.profile ?? Profile()
        profile.addressAs = Self.text(addressAs)
        profile.occupation = Self.text(occupation)
        profile.about = Self.text(about)
        do {
            fill(try await api.editProfile(EditProfile(name: typed, profile: profile)))
            saved = .done
        } catch {
            saved = .failed(error.localizedDescription)
        }
    }

    static func text(_ typed: String) -> String? {
        let t = typed.trimmingCharacters(in: .whitespacesAndNewlines)
        return t.isEmpty ? nil : t
    }
}

/// A role in words.
func roleWords(_ role: Role) -> String {
    switch role {
    case .owner: String(localized: "Owner")
    case .admin: String(localized: "Admin")
    case .member: String(localized: "Member")
    case .unknown(let other): other
    }
}

/// The app on this phone, whether the assistant follows the person's work and, for those who look after the server, the
/// server's clock.
struct GeneralSettings: View {
    let api: Api
    let manages: Bool

    var body: some View {
        PageSection(
            title: String(localized: "Language"),
            footer: String(localized: "The app speaks the phone's language; another one can be chosen for it in the phone's settings.")
        ) {
            PageRow(label: String(localized: "Open the phone's settings"), symbol: .externalLink) {
                if let url = URL(string: UIApplication.openSettingsURLString) { UIApplication.shared.open(url) }
            }
        }
        WorkFinderSection(api: api)
        LockSection()
        if manages {
            TimeZoneCard(api: api)
        }
    }
}
