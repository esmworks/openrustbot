import OrbKit
import SwiftUI

/// Keşfet › Hazır botlar › Hazır ekipler: teams of bots made at once with their first tasks and routines, the ones the
/// person wrote from their own bots or opened from a file among them.
struct TeamsSection: View {
    let api: Api
    let store: ChatStore
    let catalog: Catalog?
    /// The person's bots, which a team can be made of.
    let bots: [Bot]
    let openChat: (String) -> Void
    @State private var teams: [TemplateEntry] = []
    /// The server answered: one that has no teams keeps none either.
    @State private var read = false
    @State private var looking: KeptTeam?
    @State private var writing = false
    /// A team just written, opened once the page that wrote it has closed.
    @State private var written: KeptTeam?
    @State private var picking = false
    @State private var problem: String?

    var body: some View {
        // In a stack while there is nothing to show: a view with nothing in it never reads.
        VStack(alignment: .leading, spacing: 6) {
            if read {
                PartHeading(text: String(localized: "Ready-made teams"))
                VStack(spacing: 0) {
                    ForEach(Array(teams.enumerated()), id: \.element.id) { i, entry in
                        if i > 0 { RowDivider() }
                        Button { looking = KeptTeam(entry: entry) } label: { row(entry) }.buttonStyle(Pressed(shape: Rectangle()))
                    }
                    if !teams.isEmpty { RowDivider() }
                    if !bots.isEmpty {
                        PageRow(label: String(localized: "Make a team of your bots"), symbol: .plus) { writing = true }
                        RowDivider()
                    }
                    PageRow(label: String(localized: "Open a team file"), symbol: .folder) { picking = true }
                }
                .cardGround()
                if let problem { PartNote(text: problem, problem: true) }
            }
        }
        .task { await load() }
        .sheet(item: $looking) { team in
            TeamSheet(api: api, store: store, catalog: catalog, entry: team.entry, left: team.left, deleted: {
                looking = nil
                Task { await load() }
            }) { chat in
                looking = nil
                openChat(chat)
            }
        }
        .sheet(isPresented: $writing, onDismiss: { (looking, written) = (written, nil) }) {
            NewTeamSheet(api: api, bots: bots) { team in
                written = team
                writing = false
                Task { await load() }
            }
        }
        .fileImporter(isPresented: $picking, allowedContentTypes: [.json]) { result in
            attempt({ problem = $0 }) {
                looking = try await keepTeamFile(try result.get(), api: api)
                await load()
            }
        }
    }

    /// The teams, the person's own first; an earlier server has none.
    func load() async {
        guard let list = try? await api.teams() else { return }
        teams = list
        read = true
    }

    func row(_ entry: TemplateEntry) -> some View {
        let team = entry.template
        return VStack(alignment: .leading, spacing: 4) {
            HStack(spacing: 6) {
                ForEach(team.agents.prefix(6), id: \.key) { BotAvatar(id: $0.key, name: $0.name, avatar: $0.avatar, color: $0.color, size: 32) }
                Spacer(minLength: 8)
                Glyph.chevronRight.image(18).foregroundStyle(Palette.mutedText)
            }
            .padding(.bottom, 4)
            Text(team.name).font(.system(size: 17, weight: .medium)).foregroundStyle(Palette.foreground)
            if let about = team.description, !about.isEmpty {
                Text(about).font(.system(size: 15)).foregroundStyle(Palette.mutedText).lineLimit(3)
            }
            Text(entry.own == true ? "\(String(localized: "Yours")) · \(teamKit(team))" : teamKit(team))
                .font(.system(size: 13)).foregroundStyle(Palette.mutedText).lineLimit(1)
        }
        .multilineTextAlignment(.leading)
        .padding(.horizontal, 16)
        .padding(.vertical, 12)
        .frame(maxWidth: .infinity, alignment: .leading)
        .contentShape(Rectangle())
    }
}

/// What a team is made of, as "4 bots · 5 tasks · 1 routine".
func teamKit(_ team: TeamTemplate) -> String {
    var parts = [counted(team.agents.count, one: String(localized: "%lld bot"), other: String(localized: "%lld bots"))]
    let tasks = team.tasks?.count ?? 0
    let routines = team.routines?.count ?? 0
    if tasks > 0 { parts.append(counted(tasks, one: String(localized: "%lld task"), other: String(localized: "%lld tasks"))) }
    if routines > 0 { parts.append(counted(routines, one: String(localized: "%lld routine"), other: String(localized: "%lld routines"))) }
    return parts.joined(separator: " · ")
}

/// A team before it is made, whole: each bot with its instructions and rules, the tasks in their order, the
/// routines with their steps. After it is made, its bots and what came out differently on this server.
struct TeamSheet: View {
    let api: Api
    let store: ChatStore
    let catalog: Catalog?
    let entry: TemplateEntry
    /// What the file just written left out.
    var left: [String] = []
    let deleted: () -> Void
    let openChat: (String) -> Void
    @State private var sharing: SharedTeam?
    @State private var asking: Ask?
    @State private var answers: [String: String] = [:]
    /// Kept while the sheet is open, so asking again after a failure goes on with the team that was begun.
    @State private var run = UUID().uuidString
    @State private var busy = false
    @State private var problem: String?
    @State private var made: TemplateMade?
    @Environment(\.dismiss) private var dismiss

    struct SharedTeam: Identifiable {
        let file: URL
        var id: URL { file }
    }

    var team: TeamTemplate { entry.template }

    var body: some View {
        NavigationStack {
            ScrollView {
                VStack(alignment: .leading, spacing: 20) {
                    if let made { result(made) } else { preview }
                }
                .padding(16)
            }
            .scrollDismissesKeyboard(.immediately)
            .background(Palette.background)
            .safeAreaInset(edge: .bottom) {
                if made == nil {
                    VStack(spacing: 8) {
                        if let problem { PartNote(text: problem, problem: true) }
                        Button(action: make) {
                            if busy { ProgressView() } else { Text("Make the team") }
                        }
                        .buttonStyle(PrimaryButton())
                        .disabled(busy)
                    }
                    .padding(16)
                    .background(Palette.background)
                }
            }
            .navigationTitle(team.name)
            .navigationBarTitleDisplayMode(.inline)
            .toolbar {
                ToolbarItem(placement: .cancellationAction) { Button("Close") { dismiss() } }
                if made == nil {
                    ToolbarItem(placement: .primaryAction) {
                        Menu {
                            Button("Share the team file", glyph: .externalLink) {
                                do { sharing = SharedTeam(file: try teamFile(team)) } catch { problem = error.localizedDescription }
                            }
                            if entry.own == true {
                                Button("Delete", glyph: .trash, role: .destructive) {
                                    asking = Ask(title: String(localized: "Delete “\(team.name)”?"), words: String(localized: "The bots made from it stay."), yes: String(localized: "Delete")) {
                                        try await api.forgetTeam(entry.id)
                                        deleted()
                                    }
                                }
                            }
                        } label: { Glyph.ellipsis.image() }
                        .accessibilityLabel(Text("More"))
                    }
                }
            }
            .sheet(item: $sharing) { ShareFile(file: $0.file) }
            .asks($asking) { problem = $0 }
        }
        .onAppear {
            for q in team.params ?? [] where answers[q.key] == nil { answers[q.key] = q.default ?? "" }
        }
        .interactiveDismissDisabled(busy)
    }

    @ViewBuilder var preview: some View {
        if !left.isEmpty { lines(String(localized: "Not in the file"), left) }
        if let about = team.description, !about.isEmpty {
            Text(told(about)).font(.system(size: 17)).foregroundStyle(Palette.foreground)
        }
        if let asked = team.params, !asked.isEmpty {
            PageSection(title: String(localized: "Before it is made")) {
                ForEach(Array(asked.enumerated()), id: \.element.key) { i, q in
                    if i > 0 { RowDivider() }
                    SettingsFieldRow(label: q.label, text: Binding { answers[q.key] ?? "" } set: { answers[q.key] = $0 }, placeholder: String(localized: "Write here"))
                }
            }
        }
        PageSection(title: String(localized: "Bots"), footer: String(localized: "Tap a bot to read all of its instructions.")) {
            ForEach(Array(team.agents.enumerated()), id: \.element.key) { i, a in
                if i > 0 { RowDivider() }
                WholeRow(title: a.name, detail: ([told(a.description ?? "")] + holds(a)).filter { !$0.isEmpty }.joined(separator: "\n"), whole: whole(a)) {
                    BotAvatar(id: a.key, name: a.name, avatar: a.avatar, color: a.color, size: 40)
                }
            }
        }
        if let tasks = team.tasks, !tasks.isEmpty {
            PageSection(title: String(localized: "Tasks"), footer: String(localized: "None starts by itself. You start the first; the others begin in turn once the task they wait for is done.")) {
                ForEach(Array(tasks.enumerated()), id: \.element.key) { i, t in
                    if i > 0 { RowDivider() }
                    WholeRow(title: told(t.title), detail: order(t, in: tasks), whole: [told(t.description ?? "")]) { EmptyView() }
                }
            }
        }
        if let routines = team.routines, !routines.isEmpty {
            PageSection(title: String(localized: "Routines"), footer: String(localized: "They come switched off; turn on the ones you want on the bot's page.")) {
                ForEach(Array(routines.enumerated()), id: \.element.key) { i, r in
                    if i > 0 { RowDivider() }
                    WholeRow(title: told(r.name), detail: "\(name(r.agent)) · \(RoutineSchedule.name(ScheduleDraft(r.schedule).kind))", whole: whole(r)) { EmptyView() }
                }
            }
        }
        if let apps = team.connections, !apps.isEmpty {
            VStack(alignment: .leading, spacing: 8) {
                Text("Works with").font(.system(size: 15, weight: .medium)).foregroundStyle(Palette.mutedText).padding(.horizontal, 16)
                HStack(spacing: 8) {
                    ForEach(apps.prefix(8), id: \.self) { ServiceLogo(id: $0, name: $0, size: 32) }
                }
                .padding(.horizontal, 16)
                Text("Only suggested; you connect each with your own account.")
                    .font(.system(size: 13)).foregroundStyle(Palette.mutedText).padding(.horizontal, 16)
            }
        }
    }

    @ViewBuilder func result(_ made: TemplateMade) -> some View {
        Text("\(told(team.name)) is ready").font(.system(size: 22, weight: .semibold)).foregroundStyle(Palette.foreground)
        PageSection(title: String(localized: "Bots")) {
            ForEach(Array(made.bots.enumerated()), id: \.element.id) { i, bot in
                if i > 0 { RowDivider() }
                HStack(spacing: 12) {
                    BotAvatar(id: bot.id, name: bot.name, avatar: bot.avatar, color: bot.color, size: 40)
                    Text(bot.name).font(.system(size: 17)).foregroundStyle(Palette.foreground).frame(maxWidth: .infinity, alignment: .leading)
                    IconButton(symbol: .messageCircle, label: "Open chat") {
                        if let chat = listedChats(store, bot: bot.id).first { openChat(chat.id) }
                    }
                }
                .padding(.leading, 16)
                .padding(.trailing, 8)
                .padding(.vertical, 8)
            }
        }
        if made.tasks?.isEmpty == false {
            PartNote(text: String(localized: "The tasks are on the board and none has started. Move the first to “In progress” and its bot begins."))
        }
        if made.routines?.isEmpty == false {
            PartNote(text: String(localized: "The routines came switched off. Turn on the ones you want on the bot's page."))
        }
        if let notes = made.notes, !notes.isEmpty { lines(String(localized: "Different on this server"), notes) }
    }

    func lines(_ title: String, _ words: [String]) -> some View {
        PageSection(title: title) {
            ForEach(Array(words.enumerated()), id: \.offset) { i, line in
                if i > 0 { RowDivider() }
                Text(line).font(.system(size: 15)).foregroundStyle(Palette.foreground)
                    .padding(16).frame(maxWidth: .infinity, alignment: .leading)
            }
        }
    }

    func make() {
        busy = true
        problem = nil
        Task {
            do {
                let given = (team.params ?? []).map { TemplateAnswer(key: $0.key, value: answers[$0.key] ?? "") }
                made = try await api.makeTeam(entry.id, run: run, answers: given)
            } catch {
                problem = error.localizedDescription
            }
            busy = false
        }
    }

    /// `<<key>>` in the team's words as the person has answered it so far, else as the question's own words.
    func told(_ words: String) -> String {
        (team.params ?? []).reduce(words) { out, q in
            let given = (answers[q.key] ?? "").trimmingCharacters(in: .whitespacesAndNewlines)
            return out.replacingOccurrences(of: "<<\(q.key)>>", with: given.isEmpty ? "[\(q.label)]" : given)
        }
    }

    func name(_ key: String) -> String { team.agents.first { $0.key == key }?.name ?? key }

    /// A rule in the person's words: the command alone, without the tool it is written for and the mark that any
    /// words may follow.
    static func rules(_ list: [String]) -> String {
        list.map { rule in
            guard rule.hasPrefix("Bash("), rule.hasSuffix(")") else { return rule }
            let command = rule.dropFirst(5).dropLast()
            return String(command.hasSuffix(" *") ? command.dropLast(2) : command)
        }
        .joined(separator: ", ")
    }

    /// What holds the bot back and whom it gives work to, a line each.
    func holds(_ a: TemplateAgent) -> [String] {
        var out: [String] = []
        switch a.gates?.approval {
        case "ask": out.append(String(localized: "Asks before its steps"))
        case "auto": out.append(String(localized: "Asks about risky steps"))
        case "plan": out.append(String(localized: "Asks about its plan first"))
        default: break
        }
        if a.gates?.reviewer?.isEmpty == false { out.append(String(localized: "A second model also looks at the steps it asks about")) }
        if let ask = a.gates?.ask, !ask.isEmpty { out.append(String(localized: "Always asks: \(Self.rules(ask))")) }
        if let block = a.gates?.block, !block.isEmpty { out.append(String(localized: "Never does: \(Self.rules(block))")) }
        if let second = a.gates?.secondYes, !second.isEmpty { out.append(String(localized: "Needs a second yes: \(Self.rules(second))")) }
        let to = (a.handover?.to ?? []).compactMap { $0.agent.map(name) ?? $0.label }.joined(separator: ", ")
        if !to.isEmpty {
            out.append(a.handover?.limited == true ? String(localized: "Gives work only to \(to)") : String(localized: "Gives work to \(to)"))
        }
        if let key = a.handover?.escalateTo { out.append(String(localized: "When it is stuck, \(name(key)) gets its work")) }
        return out
    }

    func whole(_ a: TemplateAgent) -> [String] {
        var also: [String] = []
        if a.browser == true { also.append(String(localized: "Has a browser of its own")) }
        if let engine = a.engine { also.append(String(localized: "Runs on \([engine, a.model].compactMap { $0 }.joined(separator: " · "))")) }
        let skills = (a.skills ?? []).map { n in catalog?.skills?.first { $0.name == n }?.title ?? n } + (a.newSkills ?? []).map(\.name)
        if !skills.isEmpty { also.append(String(localized: "Skills: \(skills.joined(separator: ", "))")) }
        return [told(a.instructions ?? ""), also.joined(separator: "\n")] + (a.newSkills ?? []).map { "\($0.name): \($0.description)\n\n\($0.body)" }
    }

    func whole(_ r: TemplateRoutine) -> [String] {
        let steps = (r.steps ?? []).map { step in
            let who = step.bot.map { " · \(name($0))" } ?? ""
            return "\(RoutineStepsPage.title(of: step.kind))\(who): \(told(RoutineStepsPage.summary(of: step, in: r.steps ?? [], bots: [])))"
        }
        let looks = [r.settings?.watchUrl, r.settings?.checkUrl, r.settings?.checkFile].compactMap { $0 }.map(told)
        return [told(r.prompt)] + steps + looks
    }

    func order(_ t: TemplateTask, in tasks: [TemplateTask]) -> String {
        let after = (t.needs ?? []).compactMap { key in tasks.first { $0.key == key } }.map { "“\(told($0.title))”" }
        var parts = [t.agent.map(name) ?? String(localized: "Given to nobody")]
        if !after.isEmpty { parts.append(String(localized: "Once \(after.joined(separator: ", ")) is done")) }
        return parts.joined(separator: " · ")
    }
}

/// A row that opens to everything it says.
struct WholeRow<Lead: View>: View {
    let title: String
    let detail: String
    let whole: [String]
    @ViewBuilder let lead: Lead
    @State private var open = false

    var body: some View {
        VStack(alignment: .leading, spacing: 0) {
            Button { open.toggle() } label: {
                HStack(spacing: 12) {
                    lead
                    VStack(alignment: .leading, spacing: 2) {
                        Text(title).font(.system(size: 17)).foregroundStyle(Palette.foreground)
                        if !detail.isEmpty { Text(detail).font(.system(size: 15)).foregroundStyle(Palette.mutedText) }
                    }
                    .multilineTextAlignment(.leading)
                    .frame(maxWidth: .infinity, alignment: .leading)
                    (open ? Glyph.chevronDown : Glyph.chevronRight).image(18).foregroundStyle(Palette.mutedText)
                }
                .padding(.horizontal, 16)
                .padding(.vertical, 10)
                .frame(minHeight: 52)
                .contentShape(Rectangle())
            }
            .buttonStyle(Pressed(shape: Rectangle()))
            if open {
                VStack(alignment: .leading, spacing: 12) {
                    ForEach(Array(whole.filter { !$0.isEmpty }.enumerated()), id: \.offset) { _, words in
                        Text(words).font(.system(size: 15)).foregroundStyle(Palette.mutedText).textSelection(.enabled)
                    }
                }
                .padding(.horizontal, 16)
                .padding(.bottom, 14)
                .frame(maxWidth: .infinity, alignment: .leading)
            }
        }
    }
}

extension TemplateEntry: @retroactive Identifiable {}
