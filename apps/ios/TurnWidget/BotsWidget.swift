import OrbKit
import SwiftUI
import WidgetKit

struct GlanceEntry: TimelineEntry {
    let date: Date
    let glance: Glance?
    /// The person locks the app, so the bots' words stay in it.
    let locked: Bool
}

/// The bots as the app or a notice last left them; both ask for the widgets to be drawn again when that changes.
struct GlanceProvider: TimelineProvider {
    func placeholder(in context: Context) -> GlanceEntry { GlanceEntry(date: .now, glance: nil, locked: false) }

    func getSnapshot(in context: Context, completion: @escaping (GlanceEntry) -> Void) { completion(now()) }

    func getTimeline(in context: Context, completion: @escaping (Timeline<GlanceEntry>) -> Void) {
        completion(Timeline(entries: [now()], policy: .never))
    }

    private func now() -> GlanceEntry { GlanceEntry(date: .now, glance: Glance.load(), locked: Glance.locked) }
}

/// The bots with something to read, then the ones that wrote last.
struct BotsWidget: Widget {
    var body: some WidgetConfiguration {
        StaticConfiguration(kind: "bots", provider: GlanceProvider()) { entry in
            BotsWidgetView(entry: entry).containerBackground(.background, for: .widget)
        }
        .configurationDisplayName("Bots")
        .description("What your bots wrote last, and how many chats wait for you.")
        .supportedFamilies([.systemSmall, .systemMedium, .systemLarge, .accessoryCircular, .accessoryRectangular, .accessoryInline])
    }
}

struct BotsWidgetView: View {
    let entry: GlanceEntry
    @Environment(\.widgetFamily) private var family

    var bots: [Glance.Bot] { entry.glance?.ordered ?? [] }
    var waiting: Int { entry.glance?.unread.count ?? 0 }

    var body: some View {
        switch family {
        case .accessoryCircular:
            VStack(spacing: 0) {
                Image(systemName: "bubble.left")
                Text(waiting, format: .number).font(.headline)
            }
            .accessibilityElement()
            .accessibilityLabel(count)
            .widgetURL(link)
        case .accessoryInline:
            Label { count } icon: { Image(systemName: "bubble.left") }.widgetURL(link)
        case .accessoryRectangular:
            VStack(alignment: .leading, spacing: 2) {
                if let bot = bots.first {
                    Text(bot.name).font(.headline).lineLimit(1)
                    line(bot).lineLimit(2)
                } else {
                    nothing
                }
            }
            .frame(maxWidth: .infinity, alignment: .leading)
            .widgetURL(link)
        case .systemSmall:
            VStack(alignment: .leading, spacing: 6) {
                if let bot = bots.first {
                    HStack(spacing: 8) {
                        BotDot(bot: bot, size: 28)
                        Spacer(minLength: 0)
                        if waiting > 0 { Text(waiting, format: .number).font(.title2.weight(.semibold)).accessibilityLabel(count) }
                    }
                    Spacer(minLength: 0)
                    Text(bot.name).font(.subheadline.weight(.semibold)).lineLimit(1)
                    line(bot).font(.caption).foregroundStyle(.secondary).lineLimit(3)
                } else {
                    nothing
                }
            }
            .frame(maxWidth: .infinity, maxHeight: .infinity, alignment: .topLeading)
            .widgetURL(link)
        default:
            if bots.isEmpty {
                nothing
            } else {
                VStack(alignment: .leading, spacing: 10) {
                    ForEach(bots.prefix(family == .systemLarge ? 7 : 3)) { bot in
                        if let url = chatLink(bot.chat) { Link(destination: url) { row(bot) } }
                    }
                    Spacer(minLength: 0)
                }
            }
        }
    }

    func row(_ bot: Glance.Bot) -> some View {
        HStack(spacing: 10) {
            BotDot(bot: bot, size: 32)
            VStack(alignment: .leading, spacing: 1) {
                Text(bot.name).font(.subheadline.weight(.semibold)).lineLimit(1)
                line(bot).font(.caption).foregroundStyle(.secondary).lineLimit(1)
            }
            Spacer(minLength: 0)
            if entry.glance?.unread.contains(bot.chat) == true {
                Circle().fill(.blue).frame(width: 9, height: 9).accessibilityLabel(Text("Unread"))
            }
        }
    }

    /// The bot's latest words, unless the app is locked; on a locked phone the system hides them as it does notices.
    @ViewBuilder func line(_ bot: Glance.Bot) -> some View {
        if entry.locked {
            Text(entry.glance?.unread.contains(bot.chat) == true ? "New message" : "Open the app to read")
        } else {
            Text(bot.words).privacySensitive()
        }
    }

    var count: Text { waiting == 0 ? Text("Nothing to read") : Text("\(waiting) chats to read") }
    var nothing: some View { Text("Your bots show here once the app has been opened.").font(.caption).foregroundStyle(.secondary) }
    var link: URL? { bots.first.flatMap { chatLink($0.chat) } }
}

/// The bot's colour with its first letter; its picture is the server's and is not kept for the widgets.
struct BotDot: View {
    let bot: Glance.Bot
    let size: CGFloat

    var body: some View {
        Circle()
            .fill(tint)
            .frame(width: size, height: size)
            .overlay { Text(bot.name.prefix(1).uppercased()).font(.system(size: size * 0.46, weight: .semibold)).foregroundStyle(.white) }
            .accessibilityHidden(true)
    }

    var tint: Color {
        guard let hex = bot.color?.dropFirst(), hex.count == 6, let n = Int(hex, radix: 16) else { return .gray }
        return Color(red: Double(n >> 16 & 0xff) / 255, green: Double(n >> 8 & 0xff) / 255, blue: Double(n & 0xff) / 255)
    }
}

/// Opens the latest chat from Control Center, the Lock Screen or the Action button.
struct OpenBotControl: ControlWidget {
    var body: some ControlWidgetConfiguration {
        StaticControlConfiguration(kind: "open-bot") {
            ControlWidgetButton(action: OpenBot()) { Label("Open the chat", systemImage: "bubble.left") }
        }
        .displayName("Open the chat")
        .description("Opens the chat with the latest words.")
    }
}
