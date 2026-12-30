import OrbKit
import PhotosUI
import SwiftUI

/// Who the person is to their bots: their name and photo, how the bots address them, what they use the bots for and
/// what they wrote about themselves.
struct ProfileSettings: View {
    let api: Api
    /// The person's role on the server, when the server has said.
    let role: Role?
    let bots: Int
    /// How many times the server said the profile changed.
    let changes: Int
    @State private var loaded: MyProfile?
    @State private var name = ""
    @State private var addressAs = ""
    @State private var occupation = ""
    @State private var focus: ProfileFocus?
    @State private var help: Set<String> = []
    @State private var about = ""
    @State private var photo: UIImage?
    @State private var picked: PhotosPickerItem?
    @State private var problem: String?
    @State private var busy = false
    @State private var saved = Saved.nothing

    /// What help is offered for, in the order the server keeps it.
    static let helps = ["research", "writing", "documents", "web", "planning", "code", "learning"]

    var body: some View {
        VStack(alignment: .leading, spacing: 20) {
            if let loaded {
                you(loaded)
                use
                PageSection(title: String(localized: "What your bots should know"),
                            footer: String(localized: "Your bots read this in your chats with them, not in group chats. Don't write passwords or secrets.")) {
                    VStack(alignment: .leading, spacing: 4) {
                        Text("Tell them about yourself").font(.system(size: 15, weight: .medium)).foregroundStyle(Palette.mutedText)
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
            } else if problem == nil {
                ProgressView().frame(maxWidth: .infinity, minHeight: 52)
            }
            if let problem { SettingsNote(text: problem, failed: true) }
        }
        .task { attempt({ problem = $0 }, read) }
        // Changed on another device. What is being written here wins over what came, so such a form is left as it is.
        .onChange(of: changes) {
            if !busy, !changed { Task { try? await read() } }
        }
        .onChange(of: picked) { _, item in
            if let item { attempt({ problem = $0 }) { try await choose(item) } }
        }
    }

    @ViewBuilder func you(_ mine: MyProfile) -> some View {
        PageSection(title: String(localized: "You"), footer: String(localized: "Shown with your name on your profile.")) {
            HStack(spacing: 14) {
                SwiftUI.Group {
                    if let photo {
                        Image(uiImage: photo).resizable().scaledToFill()
                    } else {
                        Text(verbatim: Self.initials(mine.name)).font(.system(size: 20, weight: .semibold)).foregroundStyle(Palette.foreground)
                    }
                }
                .frame(width: 56, height: 56).background(Palette.muted).clipShape(Circle())
                .accessibilityHidden(true)
                PhotosPicker(selection: $picked, matching: .images, photoLibrary: .shared()) {
                    Text(photo == nil ? "Choose a photo" : "Change photo")
                }
                .buttonStyle(SoftButton())
                if photo != nil {
                    Button("Remove") {
                        attempt({ problem = $0 }) {
                            _ = try await api.setProfilePhoto(nil)
                            (photo, picked) = (nil, nil)
                        }
                    }
                    .font(.system(size: 16)).foregroundStyle(Palette.mutedText)
                }
                Spacer(minLength: 0)
            }
            .padding(16)
            RowDivider()
            SettingsFieldRow(label: String(localized: "Your first and last name"), text: $name)
            if let email = mine.email, !email.isEmpty {
                RowDivider()
                PageRow(label: String(localized: "Email"), value: email)
            }
            if let role {
                RowDivider()
                PageRow(label: String(localized: "Role"), value: roleWords(role))
            }
            RowDivider()
            PageRow(label: String(localized: "Your bots"), value: bots.formatted())
        }
    }

    var use: some View {
        PageSection(title: String(localized: "How you use OpenRustBot")) {
            SettingsFieldRow(label: String(localized: "How should your bots address you?"), text: $addressAs, placeholder: String(localized: "Your first name, for example."))
            RowDivider()
            SettingsFieldRow(label: String(localized: "What do you do?"), text: $occupation)
            RowDivider()
            MenuRow(label: String(localized: "Mostly for"), value: Self.words(focus)) {
                ForEach(Array(([.work, .personal, .both, nil] as [ProfileFocus?]).enumerated()), id: \.offset) { _, f in
                    MenuChoice(title: Self.words(f), picked: f == focus) { focus = f }
                }
            }
            RowDivider()
            Text("What you want help with").font(.system(size: 15, weight: .medium)).foregroundStyle(Palette.mutedText)
                .padding(.horizontal, 16).padding(.top, 12).frame(maxWidth: .infinity, alignment: .leading)
            ForEach(Self.helps, id: \.self) { h in
                ToggleRow(label: Self.help(h), isOn: Binding { help.contains(h) } set: { if $0 { help.insert(h) } else { help.remove(h) } })
            }
        }
    }

    func read() async throws {
        let mine = try await api.profile()
        fill(mine)
        photo = mine.hasPhoto == true ? try await api.profilePhoto().flatMap(Self.image) : nil
    }

    /// Whether the form holds something that is not saved.
    var changed: Bool {
        guard let loaded else { return false }
        let p = loaded.profile
        return name != loaded.name || addressAs != p?.addressAs ?? "" || occupation != p?.occupation ?? "" || focus != p?.focus
            || help != Set(p?.helpWith ?? []) || about != p?.about ?? ""
    }

    func fill(_ p: MyProfile) {
        loaded = p
        name = p.name
        addressAs = p.profile?.addressAs ?? ""
        occupation = p.profile?.occupation ?? ""
        focus = p.profile?.focus
        help = Set(p.profile?.helpWith ?? [])
        about = p.profile?.about ?? ""
    }

    func save() async {
        guard !name.typed.isEmpty else {
            saved = .failed(String(localized: "Write your name."))
            return
        }
        busy = true
        saved = .nothing
        defer { busy = false }
        // What this app has no words for goes back as it was.
        var profile = loaded?.profile ?? Profile()
        profile.addressAs = addressAs.typedOrNone
        profile.occupation = occupation.typedOrNone
        profile.focus = focus
        profile.helpWith = Self.helps.filter(help.contains) + help.subtracting(Self.helps).sorted()
        profile.about = about.typedOrNone
        do {
            fill(try await api.editProfile(EditProfile(name: name.typed, profile: profile)))
            saved = .done
        } catch {
            saved = .failed(error.localizedDescription)
        }
    }

    /// A photo from the library, made the square the server keeps so no more than that is sent.
    func choose(_ item: PhotosPickerItem) async throws {
        guard let data = try? await item.loadTransferable(type: Data.self), let image = UIImage(data: data), let png = squarePicture(image) else {
            throw Said(String(localized: "The photo could not be read."))
        }
        _ = try await api.setProfilePhoto(pngDataURL(png))
        photo = UIImage(data: png)
    }

    static func image(_ url: String) -> UIImage? {
        guard let at = url.range(of: ";base64,"), let data = Data(base64Encoded: String(url[at.upperBound...])) else { return nil }
        return UIImage(data: data)
    }

    static func initials(_ name: String) -> String {
        name.split(separator: " ").prefix(2).compactMap(\.first).map(String.init).joined().uppercased()
    }

    static func words(_ focus: ProfileFocus?) -> String {
        switch focus {
        case .work: String(localized: "profile.work", defaultValue: "Work")
        case .personal: String(localized: "Personal life")
        case .both: String(localized: "Both")
        case .unknown, nil: String(localized: "Not set")
        }
    }

    static func help(_ h: String) -> String {
        switch h {
        case "research": String(localized: "Research and summaries")
        case "writing": String(localized: "Writing, email and translation")
        case "documents": String(localized: "Spreadsheets, documents and PDFs")
        case "web": String(localized: "Tasks on websites: forms, bookings, price checks")
        case "planning": String(localized: "Reminders and recurring tasks")
        case "code": String(localized: "Code and automation")
        default: String(localized: "Learning something new")
        }
    }
}
