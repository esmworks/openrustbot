import SwiftUI
import UIKit

/// The colours the app's icon comes in, the desktop's own. `icons.py` makes each from the one icon.
enum AppIcon: String, CaseIterable {
    case rust, night, light, ocean, forest, lavender, graphite

    /// The name the system knows it by; the icon the app comes with has none.
    var name: String? { self == .rust ? nil : "AppIcon-\(rawValue)" }

    @MainActor static var now: AppIcon {
        allCases.first { $0.name == UIApplication.shared.alternateIconName } ?? .rust
    }

    var title: String {
        switch self {
        case .rust: String(localized: "Rust")
        case .night: String(localized: "Night")
        case .light: String(localized: "look.light", defaultValue: "Light")
        case .ocean: String(localized: "Ocean")
        case .forest: String(localized: "Forest")
        case .lavender: String(localized: "Lavender")
        case .graphite: String(localized: "Graphite")
        }
    }
}

struct AppIconSettings: View {
    @State private var now = AppIcon.now
    @State private var problem: String?

    var body: some View {
        if UIApplication.shared.supportsAlternateIcons {
            PageSection(title: String(localized: "App icon")) {
                MenuRow(label: String(localized: "Colour"), value: now.title) {
                    ForEach(AppIcon.allCases, id: \.self) { icon in MenuChoice(title: icon.title, picked: icon == now) { choose(icon) } }
                }
            }
            if let problem { ProblemLine(text: problem) }
        }
    }

    func choose(_ icon: AppIcon) {
        attempt({ problem = $0 }) {
            try await UIApplication.shared.setAlternateIconName(icon.name)
            now = icon
        }
    }
}
