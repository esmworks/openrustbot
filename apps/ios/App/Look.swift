import Foundation
import SwiftUI
import UIKit

/// How the app looks on this phone: light or dark, the shade of the dark, the colour of what is on, and the size of a
/// chat's words. Kept on the phone. `Palette` reads it, so a change is drawn everywhere at once.
///
/// It is written on the main thread only, and read while views are drawn there.
@Observable
final class Look: @unchecked Sendable {
    static let now = Look()

    enum Theme: String, CaseIterable { case system, light, dark }
    enum Shade: String, CaseIterable { case graphite, black, harbor, umber, dusk }
    enum Accent: String, CaseIterable { case blue, green, purple, pink, orange, teal, graphite }

    var theme: Theme { didSet { UserDefaults.standard.set(theme.rawValue, forKey: "look.theme") } }
    var shade: Shade { didSet { UserDefaults.standard.set(shade.rawValue, forKey: "look.shade"); tones = Tones(shade, accent) } }
    var accent: Accent { didSet { UserDefaults.standard.set(accent.rawValue, forKey: "look.accent"); tones = Tones(shade, accent) } }
    /// How large a chat's words are drawn, against their usual size.
    var words: Double { didSet { UserDefaults.standard.set(words, forKey: "look.words") } }
    private(set) var tones: Tones

    static let sizes: [Double] = [0.88, 1, 1.12, 1.25, 1.5]

    private init() {
        let kept = UserDefaults.standard
        let shade = Shade(rawValue: kept.string(forKey: "look.shade") ?? "") ?? .graphite
        let accent = Accent(rawValue: kept.string(forKey: "look.accent") ?? "") ?? .blue
        theme = Theme(rawValue: kept.string(forKey: "look.theme") ?? "") ?? .system
        let size = kept.double(forKey: "look.words")
        words = Self.sizes.contains(size) ? size : 1
        self.shade = shade
        self.accent = accent
        tones = Tones(shade, accent)
    }

    var scheme: ColorScheme? {
        switch theme {
        case .system: nil
        case .light: .light
        case .dark: .dark
        }
    }

    /// The font of a chat's words.
    var chat: Font { .system(size: (17 * words).rounded()) }
}

extension Look.Accent {
    var rgb: UInt32 {
        switch self {
        case .blue: 0x4F6BED
        case .green: 0x2B8152
        case .purple: 0x7247C9
        case .pink: 0xC03B7A
        case .orange: 0xC25E14
        case .teal: 0x16807C
        case .graphite: 0x4E5560
        }
    }
}

/// The greys of the app in one shade, made once when the shade is chosen. The shades are the neutral dark with a
/// little colour in it at the same lightness, so words and borders read the same on them; light is the same in all.
struct Tones: Sendable {
    let background, foreground, card, primary, onPrimary, muted, mutedText, border, outline, sidebar, accent, bubble, brand: Color

    init(_ shade: Look.Shade, _ chosen: Look.Accent) {
        // As OKLCH chroma and hue: a slate blue, a warm brown, a violet.
        let tint: (Double, Double) = switch shade {
        case .graphite, .black: (0, 0)
        case .harbor: (0.018, 255)
        case .umber: (0.013, 65)
        case .dusk: (0.032, 295)
        }
        func ground(_ light: UInt32, _ dark: UInt32) -> Color { Palette.pair(light, Self.tinted(dark, tint.0, tint.1)) }
        // Words take a third of it, so that they stay plain.
        func ink(_ light: UInt32, _ dark: UInt32) -> Color { Palette.pair(light, Self.tinted(dark, tint.0 / 3, tint.1)) }
        let black = shade == .black
        background = ground(0xFAFAFA, black ? 0 : 0x070707)
        sidebar = ground(0xF5F5F5, black ? 0 : 0x040404)
        card = ground(0xFFFFFF, black ? 0x0C0C0C : 0x121212)
        muted = ground(0xF0F0F0, 0x1B1B1B)
        border = ground(0xE1E1E1, 0x1D1D1D)
        outline = ground(0xD0D0D0, 0x383838)
        accent = ground(0xEBEBEB, 0x1F1F1F)
        bubble = ground(0xF5F5F5, black ? 0x101010 : 0x161616)
        foreground = ink(0x121212, 0xEEEEEE)
        primary = ink(0x161616, 0xEEEEEE)
        onPrimary = ground(0xFAFAFA, 0x0B0B0B)
        mutedText = ink(0x636363, 0x8F8F8F)
        brand = Palette.pair(chosen.rgb, chosen.rgb)
    }

    /// A neutral grey with some colour put in it, at the lightness it had.
    static func tinted(_ grey: UInt32, _ chroma: Double, _ hue: Double) -> UInt32 {
        guard chroma > 0 else { return grey }
        let v = Double(grey & 0xFF) / 255
        // A grey's lightness in OKLab is the cube root of its light.
        let l = cbrt(v <= 0.04045 ? v / 12.92 : pow((v + 0.055) / 1.055, 2.4))
        let (a, b) = (chroma * cos(hue * .pi / 180), chroma * sin(hue * .pi / 180))
        let (x, y, z) = (pow(l + 0.3963377774 * a + 0.2158037573 * b, 3), pow(l - 0.1055613458 * a - 0.0638541728 * b, 3),
                         pow(l - 0.0894841775 * a - 1.2914855480 * b, 3))
        func channel(_ light: Double) -> UInt32 {
            let c = max(0, light)
            return UInt32((min(1, c <= 0.0031308 ? c * 12.92 : 1.055 * pow(c, 1 / 2.4) - 0.055) * 255).rounded())
        }
        return channel(4.0767416621 * x - 3.3077115913 * y + 0.2309699292 * z) << 16
            | channel(-1.2684380046 * x + 2.6097574011 * y - 0.3413193965 * z) << 8
            | channel(-0.0041960863 * x - 0.7034186147 * y + 1.7076147010 * z)
    }
}

/// The settings page of all that.
struct LookSettings: View {
    @AppStorage("showWholeTurns") private var showAll = false

    var body: some View {
        let look = Look.now
        PageSection(title: String(localized: "Theme")) {
            MenuRow(label: String(localized: "Theme"), value: name(look.theme)) {
                ForEach(Look.Theme.allCases, id: \.self) { t in MenuChoice(title: name(t), picked: t == look.theme) { look.theme = t } }
            }
            if look.theme != .light {
                RowDivider()
                MenuRow(label: String(localized: "Dark shade"), value: name(look.shade)) {
                    ForEach(Look.Shade.allCases, id: \.self) { s in MenuChoice(title: name(s), picked: s == look.shade) { look.shade = s } }
                }
            }
        }
        PageSection(title: String(localized: "Accent colour"), footer: String(localized: "The colour of what is chosen, sent and on.")) {
            HStack(spacing: 0) {
                ForEach(Look.Accent.allCases, id: \.self) { a in
                    Button { look.accent = a } label: {
                        Circle().fill(Color(uiColor: UIColor(rgb: a.rgb))).frame(width: 30, height: 30)
                            .overlay { if a == look.accent { Glyph.check.image(16).foregroundStyle(.white) } }
                            .frame(maxWidth: .infinity, minHeight: 48)
                    }
                    .buttonStyle(.plain)
                    .accessibilityLabel(Text(verbatim: name(a)))
                    .accessibilityAddTraits(a == look.accent ? .isSelected : [])
                }
            }
            .padding(.horizontal, 8)
        }
        BackdropSettings()
        AppIconSettings()
        PageSection(title: String(localized: "Text"), footer: String(localized: "Makes the words of a chat bigger or smaller on this phone.")) {
            MenuRow(label: String(localized: "Text size"), value: look.words.formatted(.percent.precision(.fractionLength(0)))) {
                ForEach(Look.sizes, id: \.self) { size in
                    MenuChoice(title: size.formatted(.percent.precision(.fractionLength(0))), picked: size == look.words) { look.words = size }
                }
            }
            RowDivider()
            Text("Hello, this is how replies will look.").font(look.chat).foregroundStyle(Palette.foreground)
                .padding(16).frame(maxWidth: .infinity, alignment: .leading)
        }
        PageSection(title: String(localized: "How the bot works"),
                    footer: String(localized: "The Whole conversation under each answer opens the commands, the thinking and the words in between. Here all of it is always open. On this device.")) {
            ToggleRow(label: String(localized: "Show everything"), isOn: $showAll)
        }
    }

    func name(_ t: Look.Theme) -> String {
        switch t {
        case .system: String(localized: "look.system", defaultValue: "System")
        case .light: String(localized: "look.light", defaultValue: "Light")
        case .dark: String(localized: "look.dark", defaultValue: "Dark")
        }
    }

    func name(_ s: Look.Shade) -> String {
        switch s {
        case .graphite: String(localized: "Graphite")
        case .black: String(localized: "Pure black")
        case .harbor: String(localized: "Harbor")
        case .umber: String(localized: "Umber")
        case .dusk: String(localized: "Dusk")
        }
    }

    func name(_ a: Look.Accent) -> String {
        switch a {
        case .blue: String(localized: "Blue")
        case .green: String(localized: "Green")
        case .purple: String(localized: "Purple")
        case .pink: String(localized: "Pink")
        case .orange: String(localized: "Orange")
        case .teal: String(localized: "Teal")
        case .graphite: String(localized: "Graphite")
        }
    }
}

/// How fast a reply is read aloud, against the voice's own pace.
enum Pace: String, CaseIterable {
    case slow, normal, fast, faster
    static let key = "readAloudPace"
    static var now: Pace { Pace(rawValue: UserDefaults.standard.string(forKey: key) ?? "") ?? .normal }

    var rate: Float {
        switch self {
        case .slow: 0.8
        case .normal: 1
        case .fast: 1.25
        case .faster: 1.5
        }
    }

    var name: String {
        switch self {
        case .slow: String(localized: "Slow")
        case .normal: String(localized: "Normal")
        case .fast: String(localized: "Fast")
        case .faster: String(localized: "Faster")
        }
    }
}
