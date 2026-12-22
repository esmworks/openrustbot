import SwiftUI

/// The screen a server opens under, when the app starts and when the person moves to another server: the name, with the
/// app's own round green bot for its "o", and a row of the figures a bot can be running in from the left to stand side
/// by side, the desktop's opening screen. The one going furthest sets off first so none runs through another; once
/// there they breathe.
struct Arriving: View {
    /// Once every figure is in its place.
    let done: () -> Void
    @Environment(\.accessibilityReduceMotion) private var still
    @Environment(\.displayScale) private var scale
    @State private var set = false
    /// The figures' pictures at the size drawn, made off the main thread before they set off, so none stops midway
    /// while its own is read.
    @State private var pictures: [String: UIImage] = [:]

    var body: some View {
        GeometryReader { room in
            let row = ArrivingRow(width: room.size.width)
            VStack(spacing: (row.size * 0.7).rounded()) {
                ArrivingName(size: row.nameSize)
                    .opacity(set ? 1 : 0)
                    .offset(y: set || still ? 0 : 8)
                    .animation(.easeOut(duration: 0.6).delay(still ? 0 : 0.25), value: set)
                HStack(spacing: row.gap) {
                    ForEach(Array(runners.prefix(row.count).enumerated()), id: \.element) { index, id in
                        Runner(picture: pictures[id], size: row.size, from: room.size.width, delay: row.delay(index), set: set, still: still)
                    }
                }
            }
            .frame(width: room.size.width, height: room.size.height)
            .task {
                for id in runners.prefix(row.count) {
                    pictures[id] = await mascotPicture(id)?.byPreparingThumbnail(ofSize: CGSize(width: row.size * scale, height: row.size * scale))
                }
                // Drawn once where they set off: a picture that came with the start would appear in its place at once.
                try? await Task.sleep(for: .milliseconds(50))
                set = true
                try? await Task.sleep(for: .seconds(still ? 0.6 : row.lasts))
                if !Task.isCancelled { done() }
            }
        }
        .background(Palette.background)
        .ignoresSafeArea()
        .accessibilityElement(children: .ignore)
        .accessibilityLabel("OpenRustBot is opening…")
        .accessibilityAddTraits(.isModal)
    }
}

/// How many figures run in, how large and when, by the width there is: the desktop's measures.
struct ArrivingRow {
    static let run = 0.95
    static let apart = 0.11
    let count: Int
    let size: CGFloat
    let nameSize: CGFloat

    init(width: CGFloat) {
        let padding: CGFloat = 64
        func fit(_ n: Int) -> CGFloat {
            min(max(((width - padding) / (CGFloat(n) + CGFloat(n - 1) / 4)).rounded(.down), 44), 104)
        }
        // A figure smaller than this reads as a dot, so fewer run in instead.
        count = (4...9).last { fit($0) >= 60 } ?? 3
        size = fit(count)
        nameSize = max(min(size * 1.1, (width - padding) / 6.6), 1).rounded()
    }

    var gap: CGFloat { (size / 4).rounded() }
    /// The one going furthest, on the right, sets off first.
    func delay(_ index: Int) -> Double { Double(count - 1 - index) * Self.apart }
    /// The whole run, and a moment standing.
    var lasts: Double { Self.run + delay(0) + 0.25 }
}

/// The figures that run in, any of them, picked once for the life of the app.
@MainActor private let runners: [String] = Array(mascots.map(\.id).shuffled().prefix(9))

/// The name in heavy letters, the app's round green bot standing in for its "o".
private struct ArrivingName: View {
    let size: CGFloat

    var body: some View {
        HStack(spacing: size * 0.02) {
            Text(verbatim: "OpenRustB")
            FaceView(face: faces[0], color: Color(hex: "#56b47f")).frame(width: size * 0.7, height: size * 0.7)
            Text(verbatim: "t")
        }
        .font(.system(size: size, weight: .heavy))
        .foregroundStyle(Palette.foreground)
        .lineLimit(1)
        .fixedSize()
    }
}

/// One figure: hops while it runs, leaning into the run, brakes, leans back as it lands and stands up.
private struct Runner: View {
    let picture: UIImage?
    let size: CGFloat
    let from: CGFloat
    let delay: Double
    let set: Bool
    let still: Bool

    private struct Pose {
        var up: CGFloat = 0
        var lean = 0.0
        var scale: CGFloat = 1
    }

    var body: some View {
        if still {
            figure.opacity(set ? 1 : 0).animation(.easeOut(duration: 0.4), value: set)
        } else {
            figure
                .scaleEffect(set ? 1.015 : 1, anchor: .bottom)
                .animation(.easeInOut(duration: 1.7).repeatForever().delay(delay + ArrivingRow.run), value: set)
                .keyframeAnimator(initialValue: Pose(lean: 10), trigger: set) { view, pose in
                    view.scaleEffect(pose.scale, anchor: .bottom)
                        .rotationEffect(.degrees(pose.lean), anchor: .bottom)
                        .offset(y: -size * pose.up)
                } keyframes: { _ in
                    let run = ArrivingRow.run
                    KeyframeTrack(\.up) {
                        LinearKeyframe(0, duration: max(delay, 0.001))
                        LinearKeyframe(0.22, duration: run * 0.09)
                        LinearKeyframe(0, duration: run * 0.09)
                        LinearKeyframe(0.17, duration: run * 0.10)
                        LinearKeyframe(0, duration: run * 0.10)
                        LinearKeyframe(0.11, duration: run * 0.12)
                        LinearKeyframe(0, duration: run * 0.12)
                        LinearKeyframe(0, duration: run * 0.14)
                        LinearKeyframe(0.05, duration: run * 0.12, timingCurve: .easeInOut)
                        LinearKeyframe(0, duration: run * 0.12, timingCurve: .easeInOut)
                    }
                    KeyframeTrack(\.lean) {
                        LinearKeyframe(10, duration: max(delay, 0.001) + run * 0.18)
                        LinearKeyframe(8, duration: run * 0.20)
                        LinearKeyframe(3, duration: run * 0.24)
                        LinearKeyframe(-6, duration: run * 0.14, timingCurve: .easeOut)
                        LinearKeyframe(1, duration: run * 0.12, timingCurve: .easeInOut)
                        LinearKeyframe(0, duration: run * 0.12, timingCurve: .easeInOut)
                    }
                    KeyframeTrack(\.scale) {
                        LinearKeyframe(1, duration: max(delay, 0.001) + run * 0.62)
                        LinearKeyframe(0.96, duration: run * 0.14, timingCurve: .easeOut)
                        LinearKeyframe(1.02, duration: run * 0.12, timingCurve: .easeInOut)
                        LinearKeyframe(1, duration: run * 0.12, timingCurve: .easeInOut)
                    }
                }
                // Fast at first and braking as it arrives.
                .offset(x: set ? 0 : -from)
                .animation(.timingCurve(0.22, 0.75, 0.32, 1, duration: ArrivingRow.run).delay(delay), value: set)
        }
    }

    @ViewBuilder private var figure: some View {
        if let picture {
            Image(uiImage: picture).resizable().scaledToFit().frame(width: size, height: size)
        } else {
            Color.clear.frame(width: size, height: size)
        }
    }
}
