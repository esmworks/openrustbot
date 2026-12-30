import OrbKit
import SwiftUI

/// Steps of other people's bots that wait for the person's second yes; only a manager of the server has any.
struct SecondYesSection: View {
    let waiting: [SecondYes]
    let api: Api
    let readAgain: () async -> Bool
    /// Those answered here, hidden before the day is read again.
    @State private var answered: Set<String> = []
    @State private var problem: String?

    var body: some View {
        let open = waiting.filter { !answered.contains($0.id) }
        if !open.isEmpty {
            PageSection(title: String(localized: "Waiting for your second yes")) {
                ForEach(Array(open.enumerated()), id: \.element.id) { i, step in
                    if i > 0 { RowDivider() }
                    VStack(alignment: .leading, spacing: 6) {
                        Text("\(step.firstName) allowed a step of \(step.botName)").font(.system(size: 15)).foregroundStyle(Palette.mutedText)
                        Text(step.what).font(.system(size: 17)).foregroundStyle(Palette.foreground).textSelection(.enabled)
                        if let detail = step.detail, !detail.isEmpty {
                            Text(detail).font(.system(size: 15)).foregroundStyle(Palette.mutedText).textSelection(.enabled)
                        }
                        Text("Rule: \(step.rule)").font(.system(size: 15)).foregroundStyle(Palette.mutedText)
                        HStack(spacing: 8) {
                            Button("Refuse") { answer(step, allow: false) }.buttonStyle(SoftButton())
                            Button("Allow") { answer(step, allow: true) }.buttonStyle(PrimaryButton())
                        }
                        .padding(.top, 6)
                    }
                    .frame(maxWidth: .infinity, alignment: .leading)
                    .padding(16)
                }
            }
        }
        if let problem { ProblemLine(text: problem, comes: true) }
    }

    func answer(_ step: SecondYes, allow: Bool) {
        answered.insert(step.id)
        problem = nil
        Task {
            do {
                try await api.answerSecond(step.id, allow: allow)
                _ = await readAgain()
            } catch {
                answered.remove(step.id)
                problem = error.localizedDescription
            }
        }
    }
}

/// What the bots promised others in the person's name and still have to keep.
struct PromisesSection: View {
    let promises: [Promise]
    let api: Api
    let openChat: (String) -> Void
    let readAgain: () async -> Bool
    @State private var kept: Set<String> = []

    var body: some View {
        let open = promises.filter { !kept.contains($0.id) }
        if !open.isEmpty {
            PageSection(title: String(localized: "Promises")) {
                ForEach(Array(open.enumerated()), id: \.element.id) { i, promise in
                    if i > 0 { RowDivider() }
                    HStack(spacing: 0) {
                        PageRow(label: promise.what, detail: words(promise), destructive: (promise.due ?? "9") < today,
                                action: promise.chat.map { chat in { openChat(chat) } })
                        Button("Kept") { done(promise) }
                            .font(.system(size: 15, weight: .medium)).foregroundStyle(Palette.mutedText)
                            .frame(minHeight: 44).padding(.trailing, 16)
                    }
                }
            }
        }
    }

    /// The phone's own day, written as a promise's day is.
    var today: String {
        let d = Calendar(identifier: .gregorian).dateComponents([.year, .month, .day], from: Date())
        return String(format: "%04d-%02d-%02d", d.year ?? 0, d.month ?? 0, d.day ?? 0)
    }

    func words(_ promise: Promise) -> String {
        guard let due = promise.due else { return String(localized: "to \(promise.to)") }
        return due == today ? String(localized: "to \(promise.to), due today") : String(localized: "to \(promise.to), due \(dayWords(due))")
    }

    func done(_ promise: Promise) {
        kept.insert(promise.id)
        Task {
            do {
                try await api.promiseDone(promise.id)
                _ = await readAgain()
            } catch {
                kept.remove(promise.id)
            }
        }
    }
}

/// What the person asks a bot again and again by hand, offered as a routine.
struct RoutineIdeasSection: View {
    let ideas: [RoutineIdea]
    let api: Api
    let botName: (String) -> String
    let openChat: (String) -> Void
    /// Opens a new routine's page filled from the idea.
    let make: (RoutineIdea) -> Void
    @State private var gone: Set<[String]> = []

    var body: some View {
        let open = ideas.filter { !gone.contains([$0.bot, $0.text]) }
        if !open.isEmpty {
            PageSection(title: String(localized: "Could be routines")) {
                ForEach(Array(open.enumerated()), id: \.offset) { i, idea in
                    if i > 0 { RowDivider() }
                    VStack(alignment: .leading, spacing: 0) {
                        PageRow(label: idea.text, detail: words(idea)) { openChat(idea.chat) }
                        HStack(spacing: 8) {
                            button(String(localized: "Make a routine"), Palette.foreground) { make(idea) }
                            button(String(localized: "Not now"), Palette.mutedText) { gone.insert([idea.bot, idea.text]) }
                            button(String(localized: "Don't suggest"), Palette.mutedText) { never(idea) }
                        }
                        .padding(.horizontal, 8)
                        .padding(.bottom, 4)
                    }
                }
            }
        }
    }

    func words(_ idea: RoutineIdea) -> String {
        let said = String(localized: "To \(botName(idea.bot)) by hand on \(Int(idea.days)) days of the last four weeks")
        guard let schedule = idea.schedule else { return said }
        return String(localized: "\(said), usually \(schedule.words)")
    }

    func button(_ words: String, _ color: Color, _ act: @escaping () -> Void) -> some View {
        Button(action: act) {
            Text(words).font(.system(size: 15, weight: .medium)).foregroundStyle(color)
                .padding(.horizontal, 8).frame(minHeight: 44).contentShape(Rectangle())
        }
        .buttonStyle(.plain)
    }

    func never(_ idea: RoutineIdea) {
        gone.insert([idea.bot, idea.text])
        Task {
            // Shown again when the server did not take it, or the person would think it was settled.
            do { try await api.declineRoutineIdea(bot: idea.bot, text: idea.text) } catch { gone.remove([idea.bot, idea.text]) }
        }
    }
}
