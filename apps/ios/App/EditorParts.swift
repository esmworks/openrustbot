import SwiftUI

/// A one-line field as a row of a page section.
struct TextRow: View {
    let title: String
    @Binding var text: String
    var keyboard: UIKeyboardType = .default
    var capitalization: TextInputAutocapitalization = .sentences

    var body: some View {
        TextField(title, text: $text)
            .font(.system(size: 17))
            .foregroundStyle(Palette.foreground)
            .keyboardType(keyboard)
            .textInputAutocapitalization(capitalization)
            .padding(.horizontal, 16)
            .frame(minHeight: 52)
    }
}

/// A field of several lines, as instructions and prompts are written; it grows with what is typed.
struct TextBlock: View {
    let title: String
    @Binding var text: String
    var disabled = false

    var body: some View {
        TextField(title, text: $text, axis: .vertical)
            .font(.system(size: 17))
            .foregroundStyle(disabled ? Palette.mutedText : Palette.foreground)
            .lineLimit(4...14)
            .disabled(disabled)
            .padding(16)
            .frame(maxWidth: .infinity, alignment: .leading)
    }
}

/// A label with a switch.
struct ToggleRow: View {
    let label: String
    @Binding var isOn: Bool

    var body: some View {
        Toggle(isOn: $isOn) {
            Text(label).font(.system(size: 17)).foregroundStyle(Palette.foreground)
        }
        .tint(Palette.brand)
        .padding(.horizontal, 16)
        .frame(minHeight: 52)
    }
}

/// A row that opens a menu of choices, showing the one picked.
struct MenuRow<Choices: View>: View {
    let label: String
    let value: String
    @ViewBuilder let choices: Choices

    var body: some View {
        Menu {
            choices
        } label: {
            HStack(spacing: 8) {
                Text(label).font(.system(size: 17)).foregroundStyle(Palette.foreground)
                    .multilineTextAlignment(.leading)
                Spacer(minLength: 8)
                Text(value).font(.system(size: 17)).foregroundStyle(Palette.mutedText).lineLimit(1)
                Glyph.chevronsUpDown.image(16).foregroundStyle(Palette.mutedText)
            }
            .padding(.horizontal, 16)
            .frame(minHeight: 52)
            .contentShape(Rectangle())
        }
        .accessibilityLabel(Text(verbatim: "\(label), \(value)"))
    }
}

/// One choice of a `MenuRow`, with a check on the one picked.
struct MenuChoice: View {
    let title: String
    let picked: Bool
    let action: () -> Void

    var body: some View {
        Button(action: action) {
            if picked { Label(title, glyph: .check) } else { Text(title) }
        }
    }
}

/// What went wrong, under the fields it is about.
struct ProblemLine: View {
    let text: String
    /// Whether the page moves to it. A button in the bar can fail with this line far below, where nothing would seem to
    /// have happened; a line that shows while a person types or while a list loads stays where it is.
    var comes = false

    @Environment(\.pageScroll) private var scroll
    @State private var place = UUID()

    var body: some View {
        Text(text)
            .font(.system(size: 15))
            .foregroundStyle(Palette.destructive)
            .frame(maxWidth: .infinity, alignment: .leading)
            .padding(.horizontal, 16)
            .id(place)
            .onAppear { come() }
            .onChange(of: text) { come() }
    }

    func come() {
        guard comes, let scroll else { return }
        withMotion { scroll.scrollTo(place, anchor: .center) }
    }
}

/// A row that slides left under the finger to show a red button, as a list row does. The scroll around it keeps working:
/// only a drag that is more sideways than down moves the row.
struct SwipeToDelete: ViewModifier {
    let label: String
    let action: () -> Void
    @State private var offset: CGFloat = 0
    @State private var open = false
    private let reach: CGFloat = 88

    func body(content: Content) -> some View {
        ZStack(alignment: .trailing) {
            Button(role: .destructive) {
                open = false
                withMotion { offset = 0 }
                action()
            } label: {
                Text(label).font(.system(size: 16, weight: .medium)).foregroundStyle(.white)
                    .frame(width: reach).frame(maxHeight: .infinity)
                    .background(Palette.destructive)
            }
            .opacity(offset < 0 ? 1 : 0)
            .accessibilityHidden(true)
            content
                .offset(x: offset)
                .simultaneousGesture(
                    DragGesture(minimumDistance: 16)
                        .onChanged { drag in
                            guard abs(drag.translation.width) > abs(drag.translation.height) else { return }
                            offset = min(0, max(-reach - 20, (open ? -reach : 0) + drag.translation.width))
                        }
                        .onEnded { drag in
                            if abs(drag.translation.width) > abs(drag.translation.height) { open = (open ? -reach : 0) + drag.translation.width < -reach / 2 }
                            withMotion(.snappy) { offset = open ? -reach : 0 }
                        }
                )
        }
        .clipped()
        .accessibilityAction(named: Text(label), action)
    }
}

extension View {
    func swipeToDelete(_ label: String, action: @escaping () -> Void) -> some View {
        modifier(SwipeToDelete(label: label, action: action))
    }
}
