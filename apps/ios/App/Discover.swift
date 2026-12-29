import OrbKit
import SwiftUI

/// Keşfet: the services bots reach through connections, the ready-made bots and the skills, each on a tab of its
/// own, as the desktop and the earlier phone app lay them out.
struct DiscoverView: View {
    enum Part: Hashable, CaseIterable {
        case connections, bots, skills
    }

    let store: ChatStore
    let api: Api
    let me: Person
    /// The person looks after the server, so may give a skill to every bot on it.
    var manages = false
    let suggestions: [SkillSuggestion]
    /// Reads the skills bots proposed again; they change when one is answered.
    let reload: () async -> Void
    let openChat: (String) -> Void
    @State var part: Part
    /// The plus at the top right asks for the tab's own new thing: a server by its address, a bot, a skill.
    @State private var adding = false

    var body: some View {
        ScrollView {
            VStack(alignment: .leading, spacing: 16) {
                tabs
                switch part {
                case .connections:
                    ConnectionsPart(api: api, store: store, me: me, custom: $adding)
                case .bots:
                    StartersPart(api: api, store: store, me: me, openChat: openChat)
                case .skills:
                    SkillsPart(api: api, store: store, me: me, manages: manages, suggestions: suggestions, reload: reload, writing: $adding)
                }
            }
            .padding(16)
            .padding(.bottom, 24)
        }
        .scrollDismissesKeyboard(.immediately)
        .background(Palette.background)
        .pageBar(String(localized: "Discover"))
        .toolbar {
            ToolbarItem(placement: .topBarTrailing) {
                if part != .bots {
                    Button(addLabel, glyph: .plus) { adding = true }
                }
            }
        }
    }

    var addLabel: String {
        switch part {
        case .connections: String(localized: "Custom server")
        case .bots: ""
        case .skills: String(localized: "New skill")
        }
    }

    /// The three tabs, the chosen one on a muted ground.
    var tabs: some View {
        HStack(spacing: 4) {
            ForEach(Part.allCases, id: \.self) { p in
                let chosen = p == part
                Button { part = p } label: {
                    HStack(spacing: 6) {
                        symbol(p).image(19)
                        Text(title(p)).font(.system(size: 15, weight: chosen ? .semibold : .regular))
                    }
                    .foregroundStyle(chosen ? Palette.foreground : Palette.mutedText)
                    .lineLimit(1)
                    .minimumScaleFactor(0.75)
                    .frame(maxWidth: .infinity, minHeight: 40)
                    .background(chosen ? Palette.accent : .clear, in: RoundedRectangle(cornerRadius: 12))
                        .contentShape(Rectangle())
                }
                .buttonStyle(.plain)
                .accessibilityAddTraits(chosen ? .isSelected : [])
            }
        }
    }

    func title(_ p: Part) -> String {
        switch p {
        case .connections: String(localized: "Connections")
        case .bots: String(localized: "Ready-made bots")
        case .skills: String(localized: "Skills")
        }
    }

    func symbol(_ p: Part) -> Glyph {
        switch p {
        case .connections: .plug
        case .bots: .bot
        case .skills: .sparkles
        }
    }
}

// MARK: Parts the tabs share

/// The line under the tabs that says what the tab is for.
struct PartIntro: View {
    let text: String

    var body: some View {
        Text(text)
            .font(.system(size: 15))
            .foregroundStyle(Palette.mutedText)
            .fixedSize(horizontal: false, vertical: true)
            .padding(.horizontal, 4)
    }
}

/// A search field as the Discover tabs draw it: round ends, a hairline around it.
struct SearchBox: View {
    let prompt: String
    @Binding var text: String

    var body: some View {
        HStack(spacing: 8) {
            Glyph.search.image(22).foregroundStyle(Palette.mutedText)
            TextField(prompt, text: $text)
                .font(.system(size: 17))
                .autocorrectionDisabled()
                .textInputAutocapitalization(.never)
                .submitLabel(.search)
            if !text.isEmpty {
                Button(String(localized: "Clear"), glyph: .x) { text = "" }
                    .labelStyle(.iconOnly)
                    .foregroundStyle(Palette.mutedText)
            }
        }
        .padding(.horizontal, 16)
        .frame(height: 44)
        .background(Palette.card, in: RoundedRectangle(cornerRadius: 22))
        .overlay(RoundedRectangle(cornerRadius: 22).stroke(Palette.border, lineWidth: 1))
    }
}

/// A heading inside a tab, with a count beside it when there is one.
struct PartHeading: View {
    let text: String
    var count: Int?

    var body: some View {
        HStack(spacing: 8) {
            if let count {
                Text(text).font(.system(size: 15, weight: .semibold)).foregroundStyle(Palette.foreground)
                Text(verbatim: "\(count)").font(.system(size: 15)).foregroundStyle(Palette.mutedText)
            } else {
                Text(text).font(.system(size: 15, weight: .medium)).foregroundStyle(Palette.mutedText)
            }
        }
        .padding(.horizontal, 4)
        .padding(.top, 4)
        .accessibilityAddTraits(.isHeader)
    }
}

/// The small button at a row's end: "Manage", "Connect".
struct RowButton: View {
    let title: String
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            Text(title)
                .font(.system(size: 16, weight: .medium))
                .foregroundStyle(Palette.foreground)
                .lineLimit(1)
                .padding(.horizontal, 14)
                .frame(minHeight: 38)
                .background(Palette.muted, in: RoundedRectangle(cornerRadius: 10))
                .contentShape(RoundedRectangle(cornerRadius: 10))
        }
        .buttonStyle(.plain)
    }
}

/// The round plus that adds a ready-made bot or a skill.
struct AddDisc: View {
    let label: String
    var busy = false
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            Group {
                if busy { ProgressView() } else { Glyph.plus.image(24) }
            }
            .foregroundStyle(Palette.foreground)
            .frame(width: 44, height: 44)
            .background(Palette.muted, in: Circle())
            .contentShape(Circle())
        }
        .buttonStyle(.plain)
        .disabled(busy)
        .accessibilityLabel(Text(label))
    }
}

/// A green dot with its words, as a connection's state or a skill's bots show it.
struct StateLine: View {
    let text: String
    var ok = true

    var body: some View {
        HStack(spacing: 6) {
            Circle().fill(ok ? Palette.success : Palette.amber).frame(width: 6, height: 6)
            Text(text).font(.system(size: 15)).foregroundStyle(ok ? Palette.success : Palette.amber).lineLimit(1)
        }
    }
}

/// A line of a tab that only says something: loading, nothing found, a refusal.
struct PartNote: View {
    let text: String
    var problem = false

    var body: some View {
        Text(text)
            .font(.system(size: 15))
            .foregroundStyle(problem ? Palette.destructive : Palette.mutedText)
            .fixedSize(horizontal: false, vertical: true)
            .padding(.horizontal, 4)
    }
}

/// A ground for rows: the page's card with a hairline.
extension View {
    func cardGround() -> some View {
        background(Palette.card, in: RoundedRectangle(cornerRadius: 16))
            .overlay(RoundedRectangle(cornerRadius: 16).stroke(Palette.border, lineWidth: 1 / UIScreen.main.scale))
    }
}

/// A count of things with its noun, in the app's language: "2 skills", "1 routine, off".
func counted(_ n: Int, one: String, other: String) -> String {
    (n == 1 ? one : other).replacingOccurrences(of: "%lld", with: "\(n)")
}
