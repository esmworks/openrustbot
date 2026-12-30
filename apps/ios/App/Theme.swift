import OrbKit
import SwiftUI
import UIKit

/// The colours the app draws with, light and dark, so the phone looks like the other OpenRustBot apps. The greys and
/// the accent are those of the look chosen in the settings.
enum Palette {
    static var background: Color { Look.now.tones.background }
    static var foreground: Color { Look.now.tones.foreground }
    static var card: Color { Look.now.tones.card }
    static var primary: Color { Look.now.tones.primary }
    static var onPrimary: Color { Look.now.tones.onPrimary }
    static var muted: Color { Look.now.tones.muted }
    static var mutedText: Color { Look.now.tones.mutedText }
    static var border: Color { Look.now.tones.border }
    static var outline: Color { Look.now.tones.outline }
    static let destructive = pair(0xDC2626, 0xEF4444)
    static var brand: Color { Look.now.tones.brand }
    /// The bot list's ground, a little darker than a page's.
    static var sidebar: Color { Look.now.tones.sidebar }
    /// A row under the finger.
    static var accent: Color { Look.now.tones.accent }
    /// A bot's answer.
    static var bubble: Color { Look.now.tones.bubble }
    static let unread = pair(0x0EA5E9, 0x0EA5E9)
    static let amber = pair(0xD97706, 0xF59E0B)
    static let success = pair(0x059669, 0x34D399)

    /// A chart colour the server named, in its light and dark steps, so a chart reads alike in every app.
    static func chart(_ name: String) -> Color {
        switch name {
        case "orange": pair(0xEB6834, 0xD95926)
        case "aqua": pair(0x1BAF7A, 0x199E70)
        case "yellow": pair(0xEDA100, 0xC98500)
        case "magenta": pair(0xE87BA4, 0xD55181)
        case "green": pair(0x008300, 0x0CA30C)
        case "violet": pair(0x6250D6, 0x9085E9)
        case "red": pair(0xE34948, 0xE66767)
        default: pair(0x2A78D6, 0x3987E5)
        }
    }

    static func pair(_ light: UInt32, _ dark: UInt32) -> Color {
        Color(UIColor { $0.userInterfaceStyle == .dark ? UIColor(rgb: dark) : UIColor(rgb: light) })
    }
}

/// The height of a field or a main button.
let controlHeight: CGFloat = 48

extension UIColor {
    convenience init(rgb: UInt32) {
        self.init(red: CGFloat(rgb >> 16 & 0xFF) / 255, green: CGFloat(rgb >> 8 & 0xFF) / 255, blue: CGFloat(rgb & 0xFF) / 255, alpha: 1)
    }
}

/// `#rrggbb` read as its three channels, 0 to 1.
func rgb(hex: String) -> (Double, Double, Double)? {
    var s = hex.trimmingCharacters(in: .whitespaces)
    if s.hasPrefix("#") { s.removeFirst() }
    guard s.count == 6, let v = UInt32(s, radix: 16) else { return nil }
    return (Double(v >> 16 & 0xFF) / 255, Double(v >> 8 & 0xFF) / 255, Double(v & 0xFF) / 255)
}

/// Colours for a bot that has none of its own, picked by its id so it keeps the same one on every app. The first is
/// the app's own green, the colour a new bot starts with.
let botColors = ["#2b8152", "#4f6bed", "#7c5cff", "#c026d3", "#e11d74", "#e5484d", "#f97316", "#d4a017", "#0d9488", "#0891b2", "#64748b"]

/// A bot's colour as `#rrggbb`: its figure's, whatever it was given before it had one, else its own, else one from its
/// id, the same one the desktop picks.
func botHex(id: String, color: String?, avatar: String? = nil) -> String {
    if let avatar = avatar?.trimmingCharacters(in: .whitespacesAndNewlines), avatar.hasPrefix("object:"),
       let figure = mascot(String(avatar.dropFirst("object:".count))) { return figure.color }
    if let color, rgb(hex: color) != nil { return color }
    let sum = id.utf8.reduce(UInt32(0)) { $0 &* 31 &+ UInt32($1) }
    return botColors[Int(sum % UInt32(botColors.count))]
}

extension Color {
    /// `#rrggbb`; the brand's blue when it cannot be read.
    init(hex: String) {
        if let (r, g, b) = rgb(hex: hex) { self.init(red: r, green: g, blue: b) } else { self = Palette.brand }
    }
}

/// A colour darkened toward black the way the eye sees it (in OKLab), keeping its hue: under white text it stays the
/// bot's own colour and still reads.
func darkened(hex: String, keep share: Double) -> Color {
    guard let (r, g, b) = rgb(hex: hex) else { return Palette.primary }
    func linear(_ c: Double) -> Double { c <= 0.04045 ? c / 12.92 : pow((c + 0.055) / 1.055, 2.4) }
    func gamma(_ c: Double) -> Double { c <= 0.0031308 ? 12.92 * c : 1.055 * pow(c, 1 / 2.4) - 0.055 }
    let (lr, lg, lb) = (linear(r), linear(g), linear(b))
    let l = cbrt(0.4122214708 * lr + 0.5363325363 * lg + 0.0514459929 * lb)
    let m = cbrt(0.2119034982 * lr + 0.6806995451 * lg + 0.1073969566 * lb)
    let s = cbrt(0.0883024619 * lr + 0.2817188376 * lg + 0.6299787005 * lb)
    var lab = (
        0.2104542553 * l + 0.7936177850 * m - 0.0040720468 * s,
        1.9779984951 * l - 2.4285922050 * m + 0.4505937099 * s,
        0.0259040371 * l + 0.7827717662 * m - 0.8086757660 * s
    )
    lab = (lab.0 * share, lab.1 * share, lab.2 * share)
    let l2 = pow(lab.0 + 0.3963377774 * lab.1 + 0.2158037573 * lab.2, 3)
    let m2 = pow(lab.0 - 0.1055613458 * lab.1 - 0.0638541728 * lab.2, 3)
    let s2 = pow(lab.0 - 0.0894841775 * lab.1 - 1.2914855480 * lab.2, 3)
    let out = (
        4.0767416621 * l2 - 3.3077115913 * m2 + 0.2309699292 * s2,
        -1.2684380046 * l2 + 2.6097574011 * m2 - 0.3413193965 * s2,
        -0.0041960863 * l2 - 0.7034186147 * m2 + 1.7076147010 * s2
    )
    func clamp(_ c: Double) -> Double { min(1, max(0, gamma(c))) }
    return Color(red: clamp(out.0), green: clamp(out.1), blue: clamp(out.2))
}

/// A round button with one symbol, on a muted disc when it is one a screen leans on most.
struct IconButton: View {
    let symbol: Glyph
    let label: LocalizedStringKey
    var filled = false
    var size: CGFloat = 20
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            symbol.image(size + 2)
                .foregroundStyle(Palette.foreground)
                .frame(width: 44, height: 44)
                .background(filled ? Palette.muted : .clear, in: Circle())
                .contentShape(Circle())
        }
        .buttonStyle(Pressed(shape: Circle()))
        .accessibilityLabel(Text(label))
    }
}

/// A plain button that greys its shape while held, as rows and round buttons do.
struct Pressed<S: Shape>: ButtonStyle {
    let shape: S

    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .background(configuration.isPressed ? Palette.accent : .clear, in: shape)
    }
}

/// The main button of a screen: filled, as tall as a field.
struct PrimaryButton: ButtonStyle {
    @Environment(\.isEnabled) private var enabled

    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .font(.system(size: 17, weight: .semibold))
            .foregroundStyle(Palette.onPrimary)
            .frame(maxWidth: .infinity, minHeight: controlHeight)
            .background(Palette.primary, in: RoundedRectangle(cornerRadius: 12))
            .opacity(!enabled ? 0.5 : configuration.isPressed ? 0.85 : 1)
    }
}

/// A button that is only its words, under a screen's main one.
struct GhostButton: ButtonStyle {
    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .font(.system(size: 16, weight: .medium))
            .foregroundStyle(Palette.mutedText)
            .frame(maxWidth: .infinity, minHeight: 44)
            .opacity(configuration.isPressed ? 0.6 : 1)
    }
}

/// A heading over a part of a list, as the bot list writes them: small capitals in grey.
struct ListHeading: View {
    let text: String

    var body: some View {
        Text(text.uppercased(with: .current))
            .font(.system(size: 13, weight: .semibold))
            .tracking(0.4)
            .foregroundStyle(Palette.mutedText)
            .lineLimit(1)
            .padding(.horizontal, 12)
            .padding(.top, 10)
            .frame(maxWidth: .infinity, minHeight: 30, alignment: .leading)
            .accessibilityAddTraits(.isHeader)
    }
}

/// A section of a settings-like page: a title over a card of rows, and a line under it.
struct PageSection<Content: View>: View {
    var title: String?
    var footer: String?
    @ViewBuilder let content: Content

    var body: some View {
        VStack(alignment: .leading, spacing: 6) {
            if let title {
                Text(title).font(.system(size: 15, weight: .medium)).foregroundStyle(Palette.mutedText).padding(.horizontal, 16)
            }
            VStack(spacing: 0) { content }
                .background(Palette.card, in: RoundedRectangle(cornerRadius: 16))
                .overlay(RoundedRectangle(cornerRadius: 16).stroke(Palette.border, lineWidth: 1 / UIScreen.main.scale))
            if let footer {
                Text(footer).font(.system(size: 15)).foregroundStyle(Palette.mutedText).padding(.horizontal, 16)
            }
        }
    }
}

/// One row of a page section: a label, a value or detail, and a chevron when it opens something.
struct PageRow: View {
    let label: String
    var value: String?
    var detail: String?
    var symbol: Glyph?
    var destructive = false
    var action: (() -> Void)?

    var body: some View {
        if let action {
            Button(action: action) { content(chevron: !destructive) }.buttonStyle(Pressed(shape: Rectangle()))
        } else {
            content(chevron: false)
        }
    }

    func content(chevron: Bool) -> some View {
        HStack(spacing: 12) {
            if let symbol {
                symbol.image(22).frame(width: 24)
                    .foregroundStyle(destructive ? Palette.destructive : Palette.foreground)
            }
            VStack(alignment: .leading, spacing: 2) {
                Text(label).font(.system(size: 17)).foregroundStyle(destructive ? Palette.destructive : Palette.foreground)
                if let detail {
                    Text(detail).font(.system(size: 15)).foregroundStyle(Palette.mutedText).lineLimit(3)
                }
            }
            Spacer(minLength: 8)
            if let value {
                Text(value).font(.system(size: 17)).foregroundStyle(Palette.mutedText).lineLimit(1)
            }
            if chevron {
                Glyph.chevronRight.image(18).foregroundStyle(Palette.mutedText)
            }
        }
        .padding(.horizontal, 16)
        .padding(.vertical, 10)
        .frame(minHeight: 52)
        .contentShape(Rectangle())
    }
}

/// A line between the rows of a section.
struct RowDivider: View {
    var body: some View {
        Rectangle().fill(Palette.border).frame(height: 1 / UIScreen.main.scale).padding(.leading, 16)
    }
}

extension View {
    /// A pushed page's bar: its title in the middle, on the page's own ground.
    func pageBar(_ title: String) -> some View {
        navigationTitle(title)
            .navigationBarTitleDisplayMode(.inline)
            .toolbarBackground(Palette.background, for: .navigationBar)
    }
}

extension View {
    /// Messages scrolling under the bar fade into it instead of stopping at a sharp line.
    @ViewBuilder func softTopEdge() -> some View {
        if #available(iOS 26, *) {
            scrollEdgeEffectStyle(.soft, for: .top)
        } else {
            self
        }
    }
}

/// The app's movement, or none with Reduce Motion on in the system's settings: changes then show at once.
func motion(_ animation: Animation = .default) -> Animation? {
    UIAccessibility.isReduceMotionEnabled ? nil : animation
}

/// `withAnimation` that follows Reduce Motion.
func withMotion(_ animation: Animation = .default, _ change: () -> Void) {
    withAnimation(motion(animation), change)
}
