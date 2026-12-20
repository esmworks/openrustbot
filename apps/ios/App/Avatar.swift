import OrbKit
import SwiftUI
import UIKit

/// A bot's face: a figure of its own (`object:<id>`), else a drawn object in its colour with eyes, a picture (one the
/// server keeps, `picture:<hash>`, or one written out as a `data:` URL), a short emoji on a tint of its colour, else
/// its initial on its colour. A kept picture shows the initial until it has come, and stays the initial when the
/// server has none by that name.
struct BotAvatar: View {
    let id: String
    let name: String
    let avatar: String?
    let color: String?
    let size: CGFloat
    /// The server's pictures, given once over the server's pages; without them a kept picture shows the initial.
    @Environment(BotPictures.self) private var pictures: BotPictures?

    var body: some View {
        let hex = botHex(id: id, color: color, avatar: avatar)
        let own = avatar?.trimmingCharacters(in: .whitespacesAndNewlines) ?? ""
        Group {
            if own.hasPrefix("object:"), let figure = mascotPicture(String(own.dropFirst("object:".count))) {
                Image(uiImage: figure).resizable().scaledToFit()
            } else if let face = face(own) {
                FaceView(face: face, color: Color(hex: hex))
            } else if own.hasPrefix("data:image/"), let image = picture(own, dataURLBytes(own)) {
                Image(uiImage: image).resizable().scaledToFill().clipShape(Circle())
            } else if pictureHash(own) != nil {
                if let image = picture(own, pictures?.picture(own)) {
                    Image(uiImage: image).resizable().scaledToFill().clipShape(Circle())
                } else {
                    initialFace(hex)
                }
            } else if !own.isEmpty, own.count <= 4 {
                Text(own)
                    .font(.system(size: size * 0.5))
                    .frame(width: size, height: size)
                    .background(Color(hex: hex).opacity(0.22), in: Circle())
            } else {
                initialFace(hex)
            }
        }
        .frame(width: size, height: size)
        .accessibilityHidden(true)
        // Fetched the first time any face shows it; every other face naming it then draws it from what is kept.
        // Asked again in a new round, once the server answers after a picture could not be fetched.
        .task(id: pictureHash(own) == nil ? "" : "\(own) \(pictures?.round ?? 0)") {
            if pictureHash(own) != nil { await pictures?.load(own) }
        }
    }

    func initialFace(_ hex: String) -> some View {
        Text(initial)
            .font(.system(size: size * 0.42, weight: .semibold))
            .foregroundStyle(.white)
            .frame(width: size, height: size)
            .background(Color(hex: hex), in: Circle())
    }

    var initial: String {
        name.trimmingCharacters(in: .whitespaces).first.map { String($0).uppercased() } ?? "?"
    }

    func face(_ avatar: String) -> Face? {
        for prefix in ["object:", "shape:"] where avatar.hasPrefix(prefix) {
            let id = avatar.dropFirst(prefix.count)
            return faces.first { $0.id == id } ?? faces[0]
        }
        return nil
    }

    /// The picture of a face, decoded once by the face as written: a face is drawn on every row and header that shows
    /// the bot. `data` is read only when it is not decoded yet.
    func picture(_ avatar: String, _ data: @autoclosure () -> Data?) -> UIImage? {
        let key = avatar as NSString
        if let kept = avatarPictures.object(forKey: key) { return kept }
        guard let data = data(), let image = UIImage(data: data) else { return nil }
        avatarPictures.setObject(image, forKey: key)
        return image
    }
}

/// An object face in a bot's colour, its eyes white as on the desktop.
struct FaceView: View {
    let face: Face
    let color: Color

    var body: some View {
        let shape = outline(face)
        Canvas { context, size in
            let scale = min(size.width, size.height) / 100
            let fit = CGAffineTransform(scaleX: scale, y: scale)
            context.fill(shape.applying(fit), with: .color(color))
            // As big and as far apart as the desktop draws them (`eyes_of`).
            let (w, h, apart) = (7.5 * face.eyes.scale, 19 * face.eyes.scale, face.eyes.spacing * 1.4)
            for x in [face.eyes.x - apart / 2, face.eyes.x + apart / 2] {
                let eye = Path(roundedRect: CGRect(x: x - w / 2, y: face.eyes.y - h / 2, width: w, height: h), cornerRadius: w / 2)
                context.fill(eye.applying(fit), with: .color(.white))
            }
        }
    }
}

/// Outlines are read once; a list of bots draws the same few many times.
@MainActor private var outlines: [String: Path] = [:]

@MainActor func outline(_ face: Face) -> Path {
    if let made = outlines[face.id] { return made }
    let path = svgPath(face.path)
    outlines[face.id] = path
    return path
}

/// An SVG path's `d`, as far as the faces use it: moves, lines, curves and elliptical arcs, absolute or relative.
func svgPath(_ d: String) -> Path {
    var path = Path()
    var tokens = SVGTokens(d)
    var command: Character = "M"
    var current = CGPoint.zero
    var start = CGPoint.zero
    while let next = tokens.next() {
        if case .command(let c) = next { command = c } else { tokens.pushBack(next) }
        let relative = command.isLowercase
        func point() -> CGPoint? {
            guard let x = tokens.number(), let y = tokens.number() else { return nil }
            return relative ? CGPoint(x: current.x + x, y: current.y + y) : CGPoint(x: x, y: y)
        }
        switch command.uppercased() {
        case "M":
            guard let p = point() else { return path }
            path.move(to: p)
            current = p
            start = p
            // Pairs after a move are lines.
            command = relative ? "l" : "L"
        case "L":
            guard let p = point() else { return path }
            path.addLine(to: p)
            current = p
        case "H":
            guard let x = tokens.number() else { return path }
            current = CGPoint(x: relative ? current.x + x : x, y: current.y)
            path.addLine(to: current)
        case "V":
            guard let y = tokens.number() else { return path }
            current = CGPoint(x: current.x, y: relative ? current.y + y : y)
            path.addLine(to: current)
        case "Q":
            guard let c = point(), let p = point() else { return path }
            path.addQuadCurve(to: p, control: c)
            current = p
        case "C":
            guard let c1 = point(), let c2 = point(), let p = point() else { return path }
            path.addCurve(to: p, control1: c1, control2: c2)
            current = p
        case "A":
            guard let rx = tokens.number(), let ry = tokens.number(), let turn = tokens.number(),
                  let large = tokens.flag(), let sweep = tokens.flag(), let p = point() else { return path }
            addArc(&path, from: current, to: p, rx: rx, ry: ry, degrees: turn, large: large != 0, sweep: sweep != 0)
            current = p
        case "Z":
            path.closeSubpath()
            current = start
        default:
            return path
        }
    }
    return path
}

/// An SVG arc from its two ends to its centre and angles (SVG 1.1, appendix F.6.5), drawn as a turned ellipse.
func addArc(_ path: inout Path, from a: CGPoint, to b: CGPoint, rx: CGFloat, ry: CGFloat, degrees: CGFloat, large: Bool, sweep: Bool) {
    var (rx, ry) = (abs(rx), abs(ry))
    guard rx > 0, ry > 0, a != b else {
        path.addLine(to: b)
        return
    }
    let phi = degrees * .pi / 180
    let (cosP, sinP) = (cos(phi), sin(phi))
    let dx = (a.x - b.x) / 2, dy = (a.y - b.y) / 2
    let x1 = cosP * dx + sinP * dy
    let y1 = -sinP * dx + cosP * dy
    let lambda = x1 * x1 / (rx * rx) + y1 * y1 / (ry * ry)
    if lambda > 1 {
        rx *= sqrt(lambda)
        ry *= sqrt(lambda)
    }
    let num = rx * rx * ry * ry - rx * rx * y1 * y1 - ry * ry * x1 * x1
    let den = rx * rx * y1 * y1 + ry * ry * x1 * x1
    let coef = (large != sweep ? 1 : -1) * sqrt(max(0, num / den))
    let cx1 = coef * rx * y1 / ry
    let cy1 = -coef * ry * x1 / rx
    let center = CGPoint(x: cosP * cx1 - sinP * cy1 + (a.x + b.x) / 2, y: sinP * cx1 + cosP * cy1 + (a.y + b.y) / 2)
    func angle(_ ux: CGFloat, _ uy: CGFloat, _ vx: CGFloat, _ vy: CGFloat) -> CGFloat {
        atan2(ux * vy - uy * vx, ux * vx + uy * vy)
    }
    let theta = angle(1, 0, (x1 - cx1) / rx, (y1 - cy1) / ry)
    var delta = angle((x1 - cx1) / rx, (y1 - cy1) / ry, (-x1 - cx1) / rx, (-y1 - cy1) / ry)
    if !sweep && delta > 0 { delta -= 2 * .pi }
    if sweep && delta < 0 { delta += 2 * .pi }
    let unit = CGAffineTransform(translationX: center.x, y: center.y).rotated(by: phi).scaledBy(x: rx, y: ry)
    path.addArc(center: .zero, radius: 1, startAngle: .radians(theta), endAngle: .radians(theta + delta), clockwise: delta < 0, transform: unit)
}

/// The commands and numbers of a path's `d`, one at a time.
struct SVGTokens {
    enum Token {
        case command(Character)
        case number(CGFloat)
    }

    private let chars: [Character]
    private var at = 0
    private var back: Token?

    init(_ d: String) { chars = Array(d) }

    mutating func pushBack(_ t: Token) { back = t }

    mutating func number() -> CGFloat? {
        guard let t = next() else { return nil }
        if case .number(let n) = t { return n }
        pushBack(t)
        return nil
    }

    /// An arc's flag, one character: SVG lets the two flags and the number after them run together, as `1 08.6`
    /// written `108.6`.
    mutating func flag() -> CGFloat? {
        if let t = back {
            back = nil
            if case .number(let n) = t { return n }
            return nil
        }
        while at < chars.count, chars[at] == " " || chars[at] == "," || chars[at].isNewline { at += 1 }
        guard at < chars.count, chars[at] == "0" || chars[at] == "1" else { return nil }
        defer { at += 1 }
        return chars[at] == "1" ? 1 : 0
    }

    mutating func next() -> Token? {
        if let t = back {
            back = nil
            return t
        }
        while at < chars.count, chars[at] == " " || chars[at] == "," || chars[at].isNewline { at += 1 }
        guard at < chars.count else { return nil }
        let c = chars[at]
        if c.isLetter, c != "e", c != "E" {
            at += 1
            return .command(c)
        }
        var text = ""
        var dot = false
        while at < chars.count {
            let ch = chars[at]
            if ch.isNumber || (ch == "-" && text.isEmpty) || (ch == "." && !dot) {
                if ch == "." { dot = true }
                text.append(ch)
                at += 1
            } else {
                break
            }
        }
        guard let n = Double(text) else {
            at += 1
            return next()
        }
        return .number(CGFloat(n))
    }
}

/// The faces' pictures decoded lately, by the face as written. `NSCache` lets go of them when memory is short.
private nonisolated(unsafe) let avatarPictures: NSCache<NSString, UIImage> = {
    let cache = NSCache<NSString, UIImage>()
    cache.countLimit = 200
    return cache
}()
