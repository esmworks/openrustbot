import ActivityKit
import OrbKit
import SwiftUI
import WidgetKit

@main
struct TurnWidgets: WidgetBundle {
    var body: some Widget {
        TurnLiveActivity()
        BotsWidget()
        OpenBotControl()
    }
}

/// A chat's work while it runs: the bot, what it is doing and for how long.
struct TurnLiveActivity: Widget {
    var body: some WidgetConfiguration {
        ActivityConfiguration(for: TurnAttributes.self) { context in
            HStack(spacing: 12) {
                Image(systemName: symbol(context.state.phase))
                    .font(.title2)
                    .foregroundStyle(tint(context.state.phase))
                VStack(alignment: .leading, spacing: 2) {
                    Text(context.attributes.bot).font(.headline)
                    Text(words(context.state.phase)).font(.subheadline).foregroundStyle(.secondary)
                }
                Spacer()
                elapsed(context.state)
            }
            .padding()
            .widgetURL(chatLink(context.attributes.chat))
        } dynamicIsland: { context in
            DynamicIsland {
                DynamicIslandExpandedRegion(.leading) {
                    Image(systemName: symbol(context.state.phase)).foregroundStyle(tint(context.state.phase))
                }
                DynamicIslandExpandedRegion(.center) {
                    Text(context.attributes.bot).font(.headline)
                }
                DynamicIslandExpandedRegion(.trailing) {
                    elapsed(context.state)
                }
                DynamicIslandExpandedRegion(.bottom) {
                    Text(words(context.state.phase)).foregroundStyle(.secondary)
                }
            } compactLeading: {
                Image(systemName: symbol(context.state.phase)).foregroundStyle(tint(context.state.phase))
            } compactTrailing: {
                elapsed(context.state)
            } minimal: {
                Image(systemName: symbol(context.state.phase)).foregroundStyle(tint(context.state.phase))
            }
            .widgetURL(chatLink(context.attributes.chat))
        }
    }

    /// Counts up while the work runs; the finished states show no clock.
    @ViewBuilder func elapsed(_ state: TurnAttributes.ContentState) -> some View {
        if state.phase == "working" || state.phase == "waiting" {
            Text(Date(timeIntervalSince1970: state.since), style: .timer)
                .monospacedDigit()
                .frame(maxWidth: 56)
                .multilineTextAlignment(.trailing)
        }
    }

    func words(_ phase: String) -> String {
        switch phase {
        case "working": String(localized: "Working")
        case "waiting": String(localized: "Waiting for you")
        case "done": String(localized: "Done")
        case "failed": String(localized: "Could not finish")
        case "stopped": String(localized: "Stopped")
        default: phase
        }
    }

    func symbol(_ phase: String) -> String {
        switch phase {
        case "waiting": "questionmark.bubble"
        case "done": "checkmark.circle"
        case "failed": "exclamationmark.triangle"
        case "stopped": "stop.circle"
        default: "ellipsis.bubble"
        }
    }

    func tint(_ phase: String) -> Color {
        switch phase {
        case "waiting": .orange
        case "done": .green
        case "failed": .red
        default: .secondary
        }
    }
}
