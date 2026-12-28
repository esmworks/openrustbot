import OrbKit
import SwiftUI

/// Tells the server what the person has in front of them, so their other devices do not show it as new. Only while the
/// app is active: behind another one, a chat left open is not looked at. A view of its own, as the messages it goes by
/// change more often than the screen around it is worth drawing again.
struct ReadTeller: View {
    let store: ChatStore
    let reports: ReadReports
    @Environment(\.scenePhase) private var scenePhase

    var body: some View {
        Color.clear
            .onChange(of: store.onScreen, initial: true) { tell() }
            .onChange(of: scenePhase) { tell() }
            .onDisappear { reports.stop() }
    }

    private func tell() {
        guard scenePhase == .active, let point = store.onScreen else { return }
        reports.read(point, known: store.reads[point.chat])
    }
}
