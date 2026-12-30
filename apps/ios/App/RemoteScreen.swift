import OrbKit
import SwiftUI
import UIKit

/// A screen of the bot's drawn on the phone: its computer's, or the page in its browser. Two fingers bring a part of it
/// closer. While the person has it, a tap is a click, a finger held a right click, a finger held and moved a drag, and
/// a finger moved the wheel; two fingers then move the picture. Otherwise nothing reaches the screen.
struct RemoteScreen: UIViewRepresentable {
    let picture: UIImage
    /// A part of the screen to draw a line around, in the screen's own pixels.
    var marked: CGRect?
    /// Sends the person's hand to the screen; none while they only watch.
    var send: ((Data) -> Void)?
    /// Takes the next tap as a place pointed at instead, in the screen's own pixels.
    var point: ((Int, Int) -> Void)?

    func makeUIView(context: Context) -> ScreenView { ScreenView() }

    func updateUIView(_ view: ScreenView, context: Context) {
        view.show(picture, marked: marked)
        view.hand(send: send, point: point)
    }

    final class ScreenView: UIScrollView, UIScrollViewDelegate, UIGestureRecognizerDelegate {
        private let image = UIImageView()
        private let mark = UIView()
        private var marked: CGRect?
        private var fitted = CGSize.zero
        private var send: ((Data) -> Void)?
        private var point: ((Int, Int) -> Void)?
        private var twice: UITapGestureRecognizer!
        private var tap: UITapGestureRecognizer!
        private var hold: UILongPressGestureRecognizer!
        private var wheel: UIPanGestureRecognizer!
        /// Where the finger was held down, until it moves far enough to drag.
        private var held: CGPoint?
        private var pulling = false
        /// The way the finger moved that is not yet a notch of the wheel.
        private var turned = CGPoint.zero

        init() {
            super.init(frame: .zero)
            delegate = self
            maximumZoomScale = 5
            showsHorizontalScrollIndicator = false
            showsVerticalScrollIndicator = false
            contentInsetAdjustmentBehavior = .never
            image.contentMode = .scaleAspectFit
            addSubview(image)
            mark.isUserInteractionEnabled = false
            mark.layer.borderColor = UIColor.systemBlue.cgColor
            mark.layer.borderWidth = 2
            mark.layer.cornerRadius = 4
            mark.backgroundColor = .systemBlue.withAlphaComponent(0.12)
            mark.isHidden = true
            image.addSubview(mark)
            twice = UITapGestureRecognizer(target: self, action: #selector(tappedTwice))
            twice.numberOfTapsRequired = 2
            tap = UITapGestureRecognizer(target: self, action: #selector(tapped))
            hold = UILongPressGestureRecognizer(target: self, action: #selector(heldDown))
            hold.minimumPressDuration = 0.4
            wheel = UIPanGestureRecognizer(target: self, action: #selector(moved))
            wheel.maximumNumberOfTouches = 1
            for gesture in [twice, tap, hold, wheel] as [UIGestureRecognizer] { addGestureRecognizer(gesture) }
            hand(send: nil, point: nil)
        }

        @available(*, unavailable) required init?(coder: NSCoder) { nil }

        func show(_ picture: UIImage, marked: CGRect?) {
            let other = image.image?.size != picture.size
            image.image = picture
            if other { fitted = .zero; setNeedsLayout() }
            if self.marked != marked { self.marked = marked; placeMark() }
        }

        func hand(send: ((Data) -> Void)?, point: ((Int, Int) -> Void)?) {
            (self.send, self.point) = (send, point)
            let takes = send != nil || point != nil
            twice.isEnabled = !takes
            tap.isEnabled = takes
            hold.isEnabled = send != nil && point == nil
            wheel.isEnabled = send != nil && point == nil
            panGestureRecognizer.minimumNumberOfTouches = wheel.isEnabled ? 2 : 1
        }

        override func layoutSubviews() {
            super.layoutSubviews()
            // Laid out again only when the room or the picture's shape changes: a scroll lays out as well.
            if fitted != bounds.size, let size = image.image?.size, size.width > 0, bounds.width > 0 {
                fitted = bounds.size
                zoomScale = 1
                let scale = min(bounds.width / size.width, bounds.height / size.height)
                image.frame = CGRect(x: 0, y: 0, width: size.width * scale, height: size.height * scale)
                contentSize = image.frame.size
                placeMark()
            }
            center()
        }

        /// What is smaller than the room stands in its middle.
        private func center() {
            let x = max(0, (bounds.width - contentSize.width) / 2), y = max(0, (bounds.height - contentSize.height) / 2)
            let inset = UIEdgeInsets(top: y, left: x, bottom: y, right: x)
            if contentInset != inset { contentInset = inset }
        }

        private func placeMark() {
            mark.isHidden = marked == nil
            guard let marked else { return }
            let scale = image.bounds.width / CGFloat(BotScreen.width)
            mark.frame = marked.applying(CGAffineTransform(scaleX: scale, y: scale)).insetBy(dx: -2, dy: -2)
        }

        func viewForZooming(in scrollView: UIScrollView) -> UIView? { image }
        func scrollViewDidZoom(_ scrollView: UIScrollView) { center() }

        private func place(_ gesture: UIGestureRecognizer) -> (x: Int, y: Int) {
            BotScreen.point(gesture.location(in: image), in: image.bounds.size)
        }

        @objc private func tappedTwice(_ tap: UITapGestureRecognizer) {
            if zoomScale > 1 { return setZoomScale(1, animated: true) }
            let at = tap.location(in: image)
            let size = CGSize(width: bounds.width / 2.5, height: bounds.height / 2.5)
            zoom(to: CGRect(x: at.x - size.width / 2, y: at.y - size.height / 2, width: size.width, height: size.height), animated: true)
        }

        @objc private func tapped(_ tap: UITapGestureRecognizer) {
            // A tap beside the picture is not on the screen.
            guard image.bounds.contains(tap.location(in: image)) else { return }
            let at = place(tap)
            if let point { return point(at.x, at.y) }
            send?(RfbInput.click(.left, x: at.x, y: at.y))
        }

        @objc private func heldDown(_ hold: UILongPressGestureRecognizer) {
            let at = place(hold), here = hold.location(in: self)
            switch hold.state {
            case .began:
                held = here
                pulling = false
                UIImpactFeedbackGenerator(style: .medium).impactOccurred()
                send?(RfbInput.pointer(nil, x: at.x, y: at.y))
            case .changed:
                guard let held else { return }
                if !pulling {
                    guard hypot(here.x - held.x, here.y - held.y) > 6 else { return }
                    pulling = true
                    // The button goes down where the finger was held, not where it has come to since.
                    let from = BotScreen.point(convert(held, to: image), in: image.bounds.size)
                    send?(RfbInput.pointer(.left, x: from.x, y: from.y))
                }
                send?(RfbInput.pointer(.left, x: at.x, y: at.y))
            case .ended where !pulling:
                held = nil
                send?(RfbInput.click(.right, x: at.x, y: at.y))
            default:
                // A drag broken off lets the button go as well, or it would stay down on the screen.
                if pulling { send?(RfbInput.pointer(nil, x: at.x, y: at.y)) }
                (held, pulling) = (nil, false)
            }
        }

        @objc private func moved(_ pan: UIPanGestureRecognizer) {
            if pan.state == .began { turned = .zero }
            let by = pan.translation(in: self)
            pan.setTranslation(.zero, in: self)
            turned.x += by.x
            turned.y += by.y
            // A notch moves a page about a hundred of its pixels, so the page keeps up with the finger.
            let notch = max(8, 100 * image.frame.width / CGFloat(BotScreen.width))
            let at = place(pan)
            while abs(turned.y) >= notch {
                send?(RfbInput.click(turned.y > 0 ? .wheelUp : .wheelDown, x: at.x, y: at.y))
                turned.y -= turned.y > 0 ? notch : -notch
            }
            while abs(turned.x) >= notch {
                send?(RfbInput.click(turned.x > 0 ? .wheelLeft : .wheelRight, x: at.x, y: at.y))
                turned.x -= turned.x > 0 ? notch : -notch
            }
        }
    }
}

/// The phone's keyboard for the bot's screen: what is typed goes there as it is typed, and nothing is kept here.
struct ScreenKeys: UIViewRepresentable {
    @Binding var open: Bool
    let type: (String) -> Void
    let delete: () -> Void

    func makeUIView(context: Context) -> KeysView { KeysView() }

    func updateUIView(_ view: KeysView, context: Context) {
        view.typed = type
        view.deleted = delete
        view.closed = { open = false }
        // Told after this update: a change of the keyboard in the middle of one changes the page under it.
        if open != view.isFirstResponder {
            let open = open
            Task { @MainActor in
                if open { view.becomeFirstResponder() } else { view.resignFirstResponder() }
            }
        }
    }

    final class KeysView: UIView, UIKeyInput {
        var typed: (String) -> Void = { _ in }
        var deleted: () -> Void = {}
        var closed: () -> Void = {}
        // The field on the screen is not known here, so nothing the phone would change or remember is typed.
        var autocorrectionType = UITextAutocorrectionType.no
        var autocapitalizationType = UITextAutocapitalizationType.none
        var spellCheckingType = UITextSpellCheckingType.no
        var smartQuotesType = UITextSmartQuotesType.no
        var smartDashesType = UITextSmartDashesType.no
        var smartInsertDeleteType = UITextSmartInsertDeleteType.no

        override var canBecomeFirstResponder: Bool { true }
        var hasText: Bool { true }
        func insertText(_ text: String) { typed(text) }
        func deleteBackward() { deleted() }

        override func resignFirstResponder() -> Bool {
            let gone = super.resignFirstResponder()
            if gone { closed() }
            return gone
        }
    }
}

/// The keys a phone's keyboard has not, over it, and the words on the phone's clipboard typed at once.
struct ScreenKeyBar: View {
    let send: (Data) -> Void
    /// The next letter is pressed with Control.
    @Binding var control: Bool

    /// The longest paste typed, letter by letter.
    private static let most = 5000

    var body: some View {
        ScrollView(.horizontal, showsIndicators: false) {
            HStack(spacing: 8) {
                key(Text(verbatim: "Esc"), .escape)
                key(Text(verbatim: "Tab"), .tab)
                Button { control.toggle() } label: { Text(verbatim: "Ctrl") }
                    .buttonStyle(ScreenKeyStyle(on: control))
                    .accessibilityAddTraits(control ? .isSelected : [])
                arrow(.chevronLeft, "Left", .left)
                arrow(.chevronUp, "Up", .up)
                arrow(.chevronDown, "Down", .down)
                arrow(.chevronRight, "Right", .right)
                Button("Paste") {
                    guard let words = UIPasteboard.general.string else { return }
                    send(RfbInput.type(String(words.prefix(Self.most))))
                }
                .buttonStyle(ScreenKeyStyle())
            }
            .padding(.horizontal, 12)
            .padding(.vertical, 6)
            // The arrows point the way they move, whichever way the app's words are read.
            .environment(\.layoutDirection, .leftToRight)
        }
    }

    private func press(_ key: RfbInput.Key) {
        send(RfbInput.press(key, control: control))
        control = false
    }

    private func key(_ name: Text, _ key: RfbInput.Key) -> some View {
        Button { press(key) } label: { name }.buttonStyle(ScreenKeyStyle())
    }

    private func arrow(_ glyph: Glyph, _ name: LocalizedStringKey, _ key: RfbInput.Key) -> some View {
        Button { press(key) } label: { glyph.image(18) }.buttonStyle(ScreenKeyStyle()).accessibilityLabel(Text(name))
    }
}

private struct ScreenKeyStyle: ButtonStyle {
    var on = false

    func makeBody(configuration: Configuration) -> some View {
        configuration.label
            .font(.system(size: 15, weight: .medium))
            .foregroundStyle(on ? Palette.onPrimary : Palette.foreground)
            .padding(.horizontal, 12)
            .frame(minWidth: 40, minHeight: 36)
            .background(on ? Palette.primary : configuration.isPressed ? Palette.accent : Palette.muted, in: RoundedRectangle(cornerRadius: 8))
    }
}

/// What stands where the screen would: that it is being opened, or that it closed and how to open it again.
struct ScreenWaiting: View {
    let lost: Bool
    let again: () -> Void

    var body: some View {
        VStack(spacing: 14) {
            if lost {
                Text("The screen's connection dropped.").font(.system(size: 16)).foregroundStyle(Palette.mutedText).multilineTextAlignment(.center)
                Button("Reconnect", action: again).buttonStyle(SoftButton())
            } else {
                ProgressView()
                Text("Connecting to the screen…").font(.system(size: 16)).foregroundStyle(Palette.mutedText)
            }
        }
        .padding(24)
    }
}
