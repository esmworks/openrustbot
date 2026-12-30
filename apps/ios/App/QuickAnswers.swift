import OrbKit
import SwiftUI

/// The short answers a bot offered under its reply, over the field while that reply is the chat's last message: a tap
/// sends those words as the person's next message.
struct QuickAnswers: View {
    let store: ChatStore
    let send: (String) -> Void

    var body: some View {
        let options = store.quickAnswers
        if !options.isEmpty {
            Wrapped(spacing: 8) {
                ForEach(Array(options.enumerated()), id: \.offset) { _, words in
                    Button { send(words) } label: {
                        Text(verbatim: words)
                            .font(.system(size: 15))
                            .foregroundStyle(Palette.foreground)
                            .multilineTextAlignment(.leading)
                            .padding(.horizontal, 14)
                            .padding(.vertical, 8)
                            .frame(minHeight: 40)
                            .background(Palette.muted, in: RoundedRectangle(cornerRadius: 12))
                            .contentShape(Rectangle())
                    }
                    .buttonStyle(.plain)
                }
            }
            .padding(.horizontal, 12)
            .padding(.bottom, 8)
            .accessibilityElement(children: .contain)
            .accessibilityLabel(Text("Quick answers"))
        }
    }
}

/// Puts its views side by side on as many lines as the width needs; one wider than the width breaks its own words.
struct Wrapped: Layout {
    var spacing: CGFloat = 8

    func sizeThatFits(proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) -> CGSize {
        let wide = proposal.width ?? .infinity
        let placed = places(subviews, wide: wide)
        let high = placed.map(\.maxY).max() ?? 0
        return CGSize(width: wide.isFinite ? wide : placed.map(\.maxX).max() ?? 0, height: high)
    }

    func placeSubviews(in bounds: CGRect, proposal: ProposedViewSize, subviews: Subviews, cache: inout ()) {
        for (view, place) in zip(subviews, places(subviews, wide: bounds.width)) {
            view.place(at: CGPoint(x: bounds.minX + place.minX, y: bounds.minY + place.minY), proposal: ProposedViewSize(place.size))
        }
    }

    private func places(_ subviews: Subviews, wide: CGFloat) -> [CGRect] {
        var (x, y, line): (CGFloat, CGFloat, CGFloat) = (0, 0, 0)
        return subviews.map { view in
            var size = view.sizeThatFits(.unspecified)
            if size.width > wide { size = view.sizeThatFits(ProposedViewSize(width: wide, height: nil)) }
            if x > 0, x + size.width > wide { (x, y, line) = (0, y + line + spacing, 0) }
            defer {
                x += size.width + spacing
                line = max(line, size.height)
            }
            return CGRect(origin: CGPoint(x: x, y: y), size: size)
        }
    }
}
