import CoreGraphics
import Foundation
import zlib

/// The viewer's side of RFB (the VNC protocol, RFC 6143), as the screen of a bot's computer speaks it over the server's
/// WebSocket: the handshake with no password, then the screen's changes in ZRLE, copied or raw rectangles. The sizes the
/// other side names are held to what a screen can be, before anything is kept for them.
struct RfbViewer {
    enum Event: Equatable {
        case ready(width: Int, height: Int)
        /// The screen changed.
        case drawn
    }

    struct Broken: Error, Equatable {
        let why: String
        init(_ why: String) { self.why = why }
    }

    private enum Stage { case version, security, result, start, open }

    static let raw: Int32 = 0, copy: Int32 = 1, zrle: Int32 = 16, resized: Int32 = -223
    private static let maxSide = 8192
    private static let maxName = 1 << 16
    private static let maxPacked = 64 << 20
    private static let maxClipboard = 1 << 20

    private(set) var frame = RfbFrame(width: 0, height: 0)
    private var stage = Stage.version
    private var held: [UInt8] = []
    /// ZRLE's rectangles are one zlib stream for as long as the connection is open.
    private let unpacking = Inflating()

    var isReady: Bool { stage == .open }

    /// Takes what the computer sent: what it means, and what is answered. Bytes that end within a message wait for the
    /// rest of it.
    mutating func push(_ data: Data) throws -> (events: [Event], answer: Data) {
        held.append(contentsOf: data)
        var events: [Event] = [], answer = Data(), at = 0
        while let used = try step(from: at, &events, &answer) { at += used }
        held.removeFirst(at)
        return (events, answer)
    }

    /// One message starting at `at`: how many bytes it took, or none while it is not whole.
    private mutating func step(from at: Int, _ events: inout [Event], _ answer: inout Data) throws -> Int? {
        let left = held.count - at
        guard left > 0 else { return nil }
        switch stage {
        case .version:
            guard left >= 12 else { return nil }
            guard held[at..<at + 8].elementsEqual(Array("RFB 003.".utf8)) else { throw Broken("The computer does not speak RFB.") }
            answer.append(contentsOf: Array("RFB 003.008\n".utf8))
            stage = .security
            return 12
        case .security:
            let kinds = Int(held[at])
            guard kinds > 0 else { throw Broken("The computer refused the screen.") }
            guard left >= 1 + kinds else { return nil }
            guard held[at + 1..<at + 1 + kinds].contains(1) else { throw Broken("The screen asks for a password.") }
            answer.append(1)
            stage = .result
            return 1 + kinds
        case .result:
            guard left >= 4 else { return nil }
            guard u32(at) == 0 else { throw Broken("The computer refused the screen.") }
            // Shared: the bot's own hold of the screen goes on.
            answer.append(1)
            stage = .start
            return 4
        case .start:
            guard left >= 24 else { return nil }
            let name = u32(at + 20)
            guard name <= Self.maxName else { throw Broken("The computer's name is too long.") }
            guard left >= 24 + name else { return nil }
            try resize(u16(at), u16(at + 2))
            stage = .open
            events.append(.ready(width: frame.width, height: frame.height))
            answer.append(contentsOf: Self.pixelFormat)
            answer.append(Self.encodings)
            answer.append(Self.ask(changes: false, width: frame.width, height: frame.height))
            return 24 + name
        case .open:
            return try message(from: at, &events, &answer)
        }
    }

    private mutating func message(from at: Int, _ events: inout [Event], _ answer: inout Data) throws -> Int? {
        let left = held.count - at
        switch held[at] {
        case 0:
            guard let used = try update(from: at) else { return nil }
            events.append(.drawn)
            answer.append(Self.ask(changes: true, width: frame.width, height: frame.height))
            return used
        case 1:
            guard left >= 6 else { return nil }
            let long = 6 + 6 * u16(at + 4)
            return left >= long ? long : nil
        case 2: return 1
        case 3:
            guard left >= 8 else { return nil }
            let long = u32(at + 4)
            guard long <= Self.maxClipboard else { throw Broken("The computer's clipboard is too large.") }
            return left >= 8 + long ? 8 + long : nil
        case 150: return 1
        case 248:
            guard left >= 9 else { return nil }
            let long = 9 + Int(held[at + 8])
            return left >= long ? long : nil
        case let other: throw Broken("The computer sent a message that is not known: \(other).")
        }
    }

    /// The screen's changes. They are drawn only once every rectangle has come: the zlib stream cannot be read twice.
    private mutating func update(from start: Int) throws -> Int? {
        guard held.count - start >= 4 else { return nil }
        var rects: [(x: Int, y: Int, w: Int, h: Int, kind: Int32, from: Int, long: Int)] = []
        var at = start + 4
        var (width, height) = (frame.width, frame.height)
        for _ in 0..<u16(start + 2) {
            guard held.count - at >= 12 else { return nil }
            let (x, y, w, h) = (u16(at), u16(at + 2), u16(at + 4), u16(at + 6))
            let kind = Int32(bitPattern: UInt32(u32(at + 8)))
            at += 12
            if kind == Self.resized {
                guard w <= Self.maxSide, h <= Self.maxSide else { throw Broken("The screen is too large.") }
                (width, height) = (w, h)
            } else {
                guard x + w <= width, y + h <= height else { throw Broken("A picture of the screen lies outside it.") }
            }
            let long: Int
            switch kind {
            case Self.raw: long = w * h * 4
            case Self.copy: long = 4
            case Self.zrle:
                guard held.count - at >= 4 else { return nil }
                long = u32(at)
                guard long <= Self.maxPacked else { throw Broken("A picture of the screen is too large.") }
                at += 4
            case Self.resized: long = 0
            default: throw Broken("The screen came in a form that was not asked for: \(kind).")
            }
            guard held.count - at >= long else { return nil }
            rects.append((x, y, w, h, kind, at, long))
            at += long
        }
        for r in rects {
            switch r.kind {
            case Self.raw: frame.put(raw: held, from: r.from, x: r.x, y: r.y, w: r.w, h: r.h)
            case Self.copy:
                let (fromX, fromY) = (u16(r.from), u16(r.from + 2))
                guard fromX + r.w <= frame.width, fromY + r.h <= frame.height else { throw Broken("A picture of the screen lies outside it.") }
                frame.copy(fromX: fromX, fromY: fromY, x: r.x, y: r.y, w: r.w, h: r.h)
            case Self.zrle:
                let plain = try unpacking.unpack(held[r.from..<r.from + r.long], most: r.w * r.h * 4 + (1 << 20))
                try frame.put(tiles: plain, x: r.x, y: r.y, w: r.w, h: r.h)
            default: try resize(r.w, r.h)
            }
        }
        return at - start
    }

    private mutating func resize(_ width: Int, _ height: Int) throws {
        guard width <= Self.maxSide, height <= Self.maxSide else { throw Broken("The screen is too large.") }
        frame = RfbFrame(width: width, height: height)
    }

    private func u16(_ at: Int) -> Int { Int(held[at]) << 8 | Int(held[at + 1]) }
    private func u32(_ at: Int) -> Int { u16(at) << 16 | u16(at + 2) }

    // What the viewer says.

    /// 32 bits a pixel, 24 of colour, little-endian, red at bit 16, green at 8, blue at 0.
    private static let pixelFormat: [UInt8] = [0, 0, 0, 0, 32, 24, 0, 1, 0, 255, 0, 255, 0, 255, 16, 8, 0, 0, 0, 0]

    /// The forms the screen may come in. The pointer is not asked for apart: a finger shows none, so it stays in the
    /// screen, where the person sees what the computer has under it.
    private static let encodings: Data = {
        let kinds = [zrle, copy, raw, resized]
        var out = Data([2, 0, 0, UInt8(kinds.count)])
        for kind in kinds { out.append(big: UInt32(bitPattern: kind)) }
        return out
    }()

    static func ask(changes: Bool, width: Int, height: Int) -> Data {
        var out = Data([3, changes ? 1 : 0, 0, 0, 0, 0])
        out.append(big: UInt16(width))
        out.append(big: UInt16(height))
        return out
    }
}

/// What the person's hand and keyboard are to the computer.
public enum RfbInput {
    /// A mouse button, as RFB's mask has it.
    public enum Button: UInt8, Sendable {
        case left = 1, middle = 2, right = 4
        case wheelUp = 8, wheelDown = 16, wheelLeft = 32, wheelRight = 64
    }

    public enum Key: UInt32, Sendable {
        case enter = 0xff0d, backspace = 0xff08, tab = 0xff09, escape = 0xff1b
        case left = 0xff51, up = 0xff52, right = 0xff53, down = 0xff54
        case control = 0xffe3
    }

    /// The mouse at a point of the screen with this button down, or none.
    public static func pointer(_ button: Button?, x: Int, y: Int) -> Data {
        var out = Data([5, button?.rawValue ?? 0])
        out.append(big: UInt16(clamping: x))
        out.append(big: UInt16(clamping: y))
        return out
    }

    /// The button pressed and let go there.
    public static func click(_ button: Button, x: Int, y: Int) -> Data {
        pointer(nil, x: x, y: y) + pointer(button, x: x, y: y) + pointer(nil, x: x, y: y)
    }

    static func key(_ keysym: UInt32, down: Bool) -> Data {
        var out = Data([4, down ? 1 : 0, 0, 0])
        out.append(big: keysym)
        return out
    }

    /// A key pressed and let go, with Control held around it if so.
    public static func press(_ key: Key, control: Bool = false) -> Data { press(key.rawValue, control: control) }

    /// Words as they are typed, each character a key of its own, so letters no clipboard of RFB's carries arrive too.
    public static func type(_ words: String, control: Bool = false) -> Data {
        var out = Data()
        for c in words.unicodeScalars {
            switch c {
            case "\n", "\r": out += press(.enter, control: control)
            case "\t": out += press(.tab, control: control)
            case _ where c.properties.generalCategory == .control: continue
            default: out += press(keysym(c), control: control)
            }
        }
        return out
    }

    private static func press(_ keysym: UInt32, control: Bool) -> Data {
        let held = Key.control.rawValue
        let pressed = key(keysym, down: true) + key(keysym, down: false)
        return control ? key(held, down: true) + pressed + key(held, down: false) : pressed
    }

    /// A character's X keysym: Latin-1 as itself, the rest as Unicode keysyms.
    static func keysym(_ c: Unicode.Scalar) -> UInt32 {
        (0x20...0x7e).contains(c.value) || (0xa0...0xff).contains(c.value) ? c.value : 0x0100_0000 | c.value
    }
}

private extension Data {
    mutating func append<T: FixedWidthInteger>(big value: T) {
        Swift.withUnsafeBytes(of: value.bigEndian) { append(contentsOf: $0) }
    }
}

/// The computer's screen as it stands: four bytes a pixel, blue, green, red and one unused.
struct RfbFrame {
    let width: Int, height: Int
    private(set) var pixels: [UInt32]

    init(width: Int, height: Int) {
        (self.width, self.height) = (width, height)
        pixels = Array(repeating: 0, count: width * height)
    }

    /// The pixel's red, green and blue, for the tests.
    func rgb(_ x: Int, _ y: Int) -> UInt32 { pixels[y * width + x] & 0xff_ffff }

    var image: CGImage? {
        guard width > 0, height > 0 else { return nil }
        let data = pixels.withUnsafeBytes { Data($0) }
        guard let from = CGDataProvider(data: data as CFData) else { return nil }
        let form = CGBitmapInfo(rawValue: CGImageAlphaInfo.noneSkipFirst.rawValue).union(.byteOrder32Little)
        return CGImage(width: width, height: height, bitsPerComponent: 8, bitsPerPixel: 32, bytesPerRow: width * 4,
                       space: CGColorSpaceCreateDeviceRGB(), bitmapInfo: form, provider: from, decode: nil,
                       shouldInterpolate: true, intent: .defaultIntent)
    }

    fileprivate mutating func put(raw bytes: [UInt8], from: Int, x: Int, y: Int, w: Int, h: Int) {
        var at = from
        for row in y..<y + h {
            for i in row * width + x..<row * width + x + w {
                pixels[i] = UInt32(bytes[at]) | UInt32(bytes[at + 1]) << 8 | UInt32(bytes[at + 2]) << 16
                at += 4
            }
        }
    }

    /// The two parts may overlap, so the rows are taken from the end that is not yet written over.
    fileprivate mutating func copy(fromX: Int, fromY: Int, x: Int, y: Int, w: Int, h: Int) {
        for i in 0..<h {
            let row = fromY < y ? h - 1 - i : i
            let from = (fromY + row) * width + fromX
            let taken = Array(pixels[from..<from + w])
            let to = (y + row) * width + x
            pixels.replaceSubrange(to..<to + w, with: taken)
        }
    }

    fileprivate mutating func put(tiles plain: [UInt8], x: Int, y: Int, w: Int, h: Int) throws {
        var from = Reader(bytes: plain)
        for top in stride(from: y, to: y + h, by: 64) {
            for left in stride(from: x, to: x + w, by: 64) {
                try tile(&from, x: left, y: top, w: min(64, x + w - left), h: min(64, y + h - top))
            }
        }
    }

    private mutating func tile(_ from: inout Reader, x: Int, y: Int, w: Int, h: Int) throws {
        let kind = Int(try from.byte())
        switch kind {
        case 0:
            for row in y..<y + h {
                for i in row * width + x..<row * width + x + w { pixels[i] = try from.pixel() }
            }
        case 1:
            let pixel = try from.pixel()
            for row in y..<y + h {
                for i in row * width + x..<row * width + x + w { pixels[i] = pixel }
            }
        case 2...16:
            let palette = try from.pixels(kind)
            let bits = kind == 2 ? 1 : kind <= 4 ? 2 : 4
            for row in y..<y + h {
                var byte = 0, left = 0
                for i in row * width + x..<row * width + x + w {
                    if left == 0 { (byte, left) = (Int(try from.byte()), 8) }
                    left -= bits
                    pixels[i] = try Self.of(palette, byte >> left & ((1 << bits) - 1))
                }
            }
        case 128, 130...255:
            let palette = try from.pixels(kind == 128 ? 0 : kind - 128)
            let total = w * h
            var done = 0
            while done < total {
                let pixel: UInt32, run: Int
                if kind == 128 {
                    pixel = try from.pixel()
                    run = try from.run()
                } else {
                    let i = Int(try from.byte())
                    pixel = try Self.of(palette, i & 0x7f)
                    run = i & 0x80 != 0 ? try from.run() : 1
                }
                for k in done..<min(done + run, total) { pixels[(y + k / w) * width + x + k % w] = pixel }
                done += run
            }
        default: throw RfbViewer.Broken("A part of the screen came in a form that is not known: \(kind).")
        }
    }

    private static func of(_ palette: [UInt32], _ i: Int) throws -> UInt32 {
        guard i < palette.count else { throw RfbViewer.Broken("A part of the screen names a colour it did not give.") }
        return palette[i]
    }

    private struct Reader {
        let bytes: [UInt8]
        var at = 0

        mutating func byte() throws -> UInt8 {
            guard at < bytes.count else { throw RfbViewer.Broken("A picture of the screen ended early.") }
            defer { at += 1 }
            return bytes[at]
        }

        mutating func pixel() throws -> UInt32 {
            guard at + 3 <= bytes.count else { throw RfbViewer.Broken("A picture of the screen ended early.") }
            defer { at += 3 }
            return UInt32(bytes[at]) | UInt32(bytes[at + 1]) << 8 | UInt32(bytes[at + 2]) << 16
        }

        mutating func pixels(_ count: Int) throws -> [UInt32] {
            var out: [UInt32] = []
            for _ in 0..<count { out.append(try pixel()) }
            return out
        }

        mutating func run() throws -> Int {
            var long = 1
            while true {
                let byte = try byte()
                long += Int(byte)
                if byte != 255 { return long }
            }
        }
    }
}

/// One zlib stream unpacked piece by piece.
private final class Inflating {
    private var stream = z_stream()
    private let opened: Bool

    init() {
        opened = inflateInit_(&stream, ZLIB_VERSION, Int32(MemoryLayout<z_stream>.size)) == Z_OK
    }

    deinit {
        if opened { inflateEnd(&stream) }
    }

    /// What the piece unpacks to; more than `most` is refused, so a small piece cannot fill the phone's memory.
    func unpack(_ piece: ArraySlice<UInt8>, most: Int) throws -> [UInt8] {
        guard opened else { throw RfbViewer.Broken("The screen could not be unpacked.") }
        var out: [UInt8] = []
        var part = [UInt8](repeating: 0, count: 64 << 10)
        try piece.withUnsafeBufferPointer { packed in
            stream.next_in = UnsafeMutablePointer(mutating: packed.baseAddress)
            stream.avail_in = uInt(packed.count)
            defer { stream.next_in = nil; stream.avail_in = 0 }
            while true {
                let (said, long) = part.withUnsafeMutableBufferPointer { room in
                    stream.next_out = room.baseAddress
                    stream.avail_out = uInt(room.count)
                    let said = inflate(&stream, Z_SYNC_FLUSH)
                    return (said, room.count - Int(stream.avail_out))
                }
                out.append(contentsOf: part[..<long])
                guard out.count <= most else { throw RfbViewer.Broken("A picture of the screen is too large.") }
                // With nothing left to read and room left over, all of it is out; zlib calls asking again an error.
                if said == Z_STREAM_END || said == Z_BUF_ERROR || (stream.avail_in == 0 && long < part.count) { return }
                guard said == Z_OK else { throw RfbViewer.Broken("The screen could not be unpacked.") }
            }
        }
        return out
    }
}
