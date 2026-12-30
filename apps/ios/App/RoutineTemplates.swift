import OrbKit
import SwiftUI

/// A ready-made routine a new one can start from.
struct RoutineTemplate: Identifiable {
    let id: String
    let name: String
    let prompt: String
    let schedule: Schedule
    var steps: [RoutineStep] = []
    var settings = RoutineSettings()

    struct Group: Identifiable {
        let id: String
        let name: String
        let templates: [RoutineTemplate]
    }

    static func step(_ n: Int, _ kind: StepKind, _ write: (inout RoutineStep) -> Void = { _ in }) -> RoutineStep {
        var s = RoutineStep(id: "s\(n)", kind: kind)
        write(&s)
        return s
    }

    static func agent(_ n: Int, _ prompt: String) -> RoutineStep { step(n, .agent) { $0.prompt = prompt } }

    static func approval(_ n: Int, _ question: String, days: UInt32) -> RoutineStep {
        step(n, .approval) { $0.question = question; $0.days = days }
    }

    /// What the routine's bot wrote goes on to where the routine reports.
    static func tell(_ n: Int, _ text: String? = nil) -> RoutineStep {
        step(n, .notify) { $0.withBefore = true; $0.text = text }
    }

    static func settings(_ write: (inout RoutineSettings) -> Void) -> RoutineSettings {
        var s = RoutineSettings()
        write(&s)
        return s
    }

    static var groups: [Group] {
        [
            Group(id: "mail", name: String(localized: "Mail"), templates: [
                RoutineTemplate(
                    id: "reply", name: String(localized: "Draft a reply, approve, send"),
                    prompt: String(localized: "Find the newest email in my inbox that waits for a reply and draft a short, polite answer to it. Do not send it yet."),
                    schedule: .daily(ScheduleDaily(time: "09:00")),
                    steps: [approval(1, String(localized: "Send this reply?"), days: 3),
                            agent(2, String(localized: "Send the approved reply as an answer to that email."))]),
                RoutineTemplate(
                    id: "followup", name: String(localized: "Follow up on unanswered mail"),
                    prompt: String(localized: "Look at the emails I sent in the last 7 days. Find the ones where the other person has not answered after 3 days. Skip newsletters, automatic mail and threads where no answer is expected. For each one, write a short, polite follow-up as a draft in my mail account. Do not send anything. List the drafts with who each one is for and why."),
                    schedule: .daily(ScheduleDaily(time: "09:00")),
                    steps: [approval(1, String(localized: "Send these follow-ups?"), days: 3),
                            agent(2, String(localized: "Send the follow-ups drafted in this run, each as a reply in its own conversation. Then tell me how many went out."))]),
                // Looked at every hour of a working day with no AI; a small model reads the new mail, and the bot runs,
                // and costs, only for one that needs the person today. It reads the bot's own address.
                RoutineTemplate(
                    id: "urgent", name: String(localized: "Urgent mail alert"),
                    prompt: String(localized: "An email that may be urgent came in the last hour. Tell me which one and why it needs me today, in one or two lines."),
                    schedule: .interval(ScheduleInterval(minutes: 60, days: [1, 2, 3, 4, 5], from: "09:00", to: "18:00")),
                    settings: settings {
                        var check = RoutineCheck(kind: .mail)
                        check.hours = 1
                        check.ask = String(localized: "Is any of these urgent and needs the person today?")
                        $0.checks = [check]
                    }),
            ]),
            Group(id: "meetings", name: String(localized: "Meetings"), templates: [
                RoutineTemplate(
                    id: "before", name: String(localized: "Prepare before meetings"),
                    prompt: String(localized: "A meeting starts soon. Tell me who the guests are, using my notes and memory and our past emails, what we last discussed with them, and which points are still open. Keep it short."),
                    schedule: .manual(ScheduleManual()), steps: [tell(1)],
                    settings: settings { $0.calendar = CalendarTrigger(when: .before, minutes: 30) }),
                RoutineTemplate(
                    id: "after", name: String(localized: "After the meeting"),
                    prompt: String(localized: "A meeting just ended. Write a short thank-you and next-steps email to the guests as a draft in my mail account. Do not send it. Then list the action items from the meeting with who owns each one."),
                    schedule: .manual(ScheduleManual()),
                    steps: [approval(1, String(localized: "Send this email to the guests?"), days: 3),
                            agent(2, String(localized: "Send the approved email to the guests of that meeting."))],
                    settings: settings { $0.calendar = CalendarTrigger(when: .after, minutes: 10) }),
            ]),
            Group(id: "reports", name: String(localized: "Reports"), templates: [
                RoutineTemplate(
                    id: "brief", name: String(localized: "Morning brief"),
                    prompt: String(localized: "Write my morning brief. List today's meetings from my calendar with their times and guests, the emails that need an answer from me, and the open follow-ups and tasks on my board if you have them. Keep it short: a few lines for each, the most important first."),
                    schedule: .weekdays(ScheduleWeekdays(time: "08:00")), steps: [tell(1)]),
                RoutineTemplate(
                    id: "weekly", name: String(localized: "Weekly report"),
                    prompt: String(localized: "Gather last week's results and write a short report."),
                    schedule: .weekly(ScheduleWeekly(days: [1], time: "09:00")),
                    steps: [tell(1, String(localized: "The weekly report is ready."))]),
                // The bot opens the issue and answers with its number, which is kept for the run; the run then waits for
                // GitHub's call that this issue, not another, closed, and answers the person who reported it.
                RoutineTemplate(
                    id: "issue", name: String(localized: "Bug report, issue, answer when closed"),
                    prompt: String(localized: "Open a GitHub issue for the bug report that came in. Answer with only its number as JSON, like {\"issue\": 42}, and nothing else."),
                    schedule: .manual(ScheduleManual()),
                    steps: [
                        step(1, .extract) { $0.fields = "issue=issue" },
                        step(2, .wait) {
                            $0.on = .webhook
                            $0.filter = "event=issues\naction=closed\nissue.number={{issue}}"
                            $0.days = 30
                        },
                        agent(3, String(localized: "The issue is closed. Draft a short answer telling the person who reported it that it is fixed.")),
                        approval(4, String(localized: "Send this answer?"), days: 7),
                        agent(5, String(localized: "Send the approved answer to the person who reported the bug.")),
                    ]),
            ]),
        ]
    }
}

/// The templates by what they are for; picking one fills the new routine's page, where nothing is saved yet.
struct RoutineTemplatesPage: View {
    let take: (RoutineTemplate) -> Void

    var body: some View {
        Page(title: String(localized: "Start from a template")) {
            ForEach(RoutineTemplate.groups) { group in
                PageSection(title: group.name) {
                    ForEach(Array(group.templates.enumerated()), id: \.element.id) { i, t in
                        if i > 0 { RowDivider() }
                        PageRow(label: t.name, detail: t.prompt) { take(t) }
                    }
                }
            }
        }
    }
}
