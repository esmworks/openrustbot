// Generated from crates/protocol by `cargo run -p protocol --bin gen`. Do not edit.

import Foundation

public struct ServerMsgHello: Codable, Sendable, Equatable {
    public var rev: UInt64
    public var minApp: String
    public var serverVersion: String

    public init(rev: UInt64, minApp: String, serverVersion: String) {
        self.rev = rev
        self.minApp = minApp
        self.serverVersion = serverVersion
    }
}

public struct ServerMsgMessage: Codable, Sendable, Equatable {
    public var rev: UInt64
    public var message: ChatMessage
    public var about: NoticeKind?
    public var hushed: Bool?

    public init(rev: UInt64, message: ChatMessage, about: NoticeKind? = nil, hushed: Bool? = nil) {
        self.rev = rev
        self.message = message
        self.about = about
        self.hushed = hushed
    }
}

public struct ServerMsgTurnStarted: Codable, Sendable, Equatable {
    public var chat: String
    public var turn: String
    public var bot: String

    public init(chat: String, turn: String, bot: String) {
        self.chat = chat
        self.turn = turn
        self.bot = bot
    }
}

public struct ServerMsgDelta: Codable, Sendable, Equatable {
    public var chat: String
    public var turn: String
    public var text: String

    public init(chat: String, turn: String, text: String) {
        self.chat = chat
        self.turn = turn
        self.text = text
    }
}

public struct ServerMsgThought: Codable, Sendable, Equatable {
    public var chat: String
    public var turn: String
    public var text: String
    public var at: Int64

    public init(chat: String, turn: String, text: String, at: Int64) {
        self.chat = chat
        self.turn = turn
        self.text = text
        self.at = at
    }
}

public struct ServerMsgTool: Codable, Sendable, Equatable {
    public var chat: String
    public var turn: String
    public var id: String
    public var name: String
    public var status: ToolStatus
    /// What the bot said it does with the call ("Checking the disk space"), once it has said so.
    public var title: String?
    /// Why the call failed, in its tool's words and shortened, when it failed and the tool said why.
    public var error: String?

    public init(chat: String, turn: String, id: String, name: String, status: ToolStatus, title: String? = nil, error: String? = nil) {
        self.chat = chat
        self.turn = turn
        self.id = id
        self.name = name
        self.status = status
        self.title = title
        self.error = error
    }
}

public struct ServerMsgTurnPlaced: Codable, Sendable, Equatable {
    public var chat: String
    public var turn: String
    public var message: String

    public init(chat: String, turn: String, message: String) {
        self.chat = chat
        self.turn = turn
        self.message = message
    }
}

public struct ServerMsgTurnSnapshot: Codable, Sendable, Equatable {
    public var chat: String
    public var turn: String
    public var bot: String
    public var parts: [Part]

    public init(chat: String, turn: String, bot: String, parts: [Part]) {
        self.chat = chat
        self.turn = turn
        self.bot = bot
        self.parts = parts
    }
}

public struct ServerMsgBot: Codable, Sendable, Equatable {
    public var rev: UInt64
    public var bot: Bot

    public init(rev: UInt64, bot: Bot) {
        self.rev = rev
        self.bot = bot
    }
}

public struct ServerMsgGroup: Codable, Sendable, Equatable {
    public var rev: UInt64
    public var group: Group

    public init(rev: UInt64, group: Group) {
        self.rev = rev
        self.group = group
    }
}

public struct ServerMsgGroupDeleted: Codable, Sendable, Equatable {
    public var rev: UInt64
    public var id: String

    public init(rev: UInt64, id: String) {
        self.rev = rev
        self.id = id
    }
}

public struct ServerMsgChat: Codable, Sendable, Equatable {
    public var rev: UInt64
    public var chat: Chat

    public init(rev: UInt64, chat: Chat) {
        self.rev = rev
        self.chat = chat
    }
}

public struct ServerMsgRoutine: Codable, Sendable, Equatable {
    public var rev: UInt64
    public var routine: Routine

    public init(rev: UInt64, routine: Routine) {
        self.rev = rev
        self.routine = routine
    }
}

public struct ServerMsgRoutineDeleted: Codable, Sendable, Equatable {
    public var rev: UInt64
    public var id: String

    public init(rev: UInt64, id: String) {
        self.rev = rev
        self.id = id
    }
}

public struct ServerMsgBotUnshared: Codable, Sendable, Equatable {
    public var rev: UInt64
    public var id: String

    public init(rev: UInt64, id: String) {
        self.rev = rev
        self.id = id
    }
}

public struct ServerMsgCard: Codable, Sendable, Equatable {
    public var rev: UInt64
    public var card: Card

    public init(rev: UInt64, card: Card) {
        self.rev = rev
        self.card = card
    }
}

public struct ServerMsgPlaces: Codable, Sendable, Equatable {
    public var rev: UInt64
    public var person: String
    public var places: [BotPlace]

    public init(rev: UInt64, person: String, places: [BotPlace]) {
        self.rev = rev
        self.person = person
        self.places = places
    }
}

public struct ServerMsgChatsDeleted: Codable, Sendable, Equatable {
    public var rev: UInt64
    public var person: String
    public var chats: [String]

    public init(rev: UInt64, person: String, chats: [String]) {
        self.rev = rev
        self.person = person
        self.chats = chats
    }
}

public struct ServerMsgTask: Codable, Sendable, Equatable {
    public var rev: UInt64
    public var person: String
    public var task: BoardTask

    public init(rev: UInt64, person: String, task: BoardTask) {
        self.rev = rev
        self.person = person
        self.task = task
    }
}

public struct ServerMsgTaskDeleted: Codable, Sendable, Equatable {
    public var rev: UInt64
    public var person: String
    public var id: String

    public init(rev: UInt64, person: String, id: String) {
        self.rev = rev
        self.person = person
        self.id = id
    }
}

public struct ServerMsgMessagesDeleted: Codable, Sendable, Equatable {
    public var rev: UInt64
    public var chat: String
    public var ids: [String]

    public init(rev: UInt64, chat: String, ids: [String]) {
        self.rev = rev
        self.chat = chat
        self.ids = ids
    }
}

public struct ServerMsgSkillSuggestionsChanged: Codable, Sendable, Equatable {
    public var rev: UInt64
    public var person: String

    public init(rev: UInt64, person: String) {
        self.rev = rev
        self.person = person
    }
}

public struct ServerMsgInstructionSuggestionsChanged: Codable, Sendable, Equatable {
    public var rev: UInt64
    public var person: String

    public init(rev: UInt64, person: String) {
        self.rev = rev
        self.person = person
    }
}

public struct ServerMsgNoteSuggestionsChanged: Codable, Sendable, Equatable {
    public var rev: UInt64
    public var person: String

    public init(rev: UInt64, person: String) {
        self.rev = rev
        self.person = person
    }
}

public struct ServerMsgGithubReposChanged: Codable, Sendable, Equatable {
    public var rev: UInt64
    public var person: String

    public init(rev: UInt64, person: String) {
        self.rev = rev
        self.person = person
    }
}

public struct ServerMsgBehaviourCasesChanged: Codable, Sendable, Equatable {
    public var rev: UInt64
    public var person: String
    public var bot: String

    public init(rev: UInt64, person: String, bot: String) {
        self.rev = rev
        self.person = person
        self.bot = bot
    }
}

public struct ServerMsgConnectionsChanged: Codable, Sendable, Equatable {
    public var rev: UInt64
    public var person: String

    public init(rev: UInt64, person: String) {
        self.rev = rev
        self.person = person
    }
}

public struct ServerMsgProfileChanged: Codable, Sendable, Equatable {
    public var rev: UInt64
    public var person: String

    public init(rev: UInt64, person: String) {
        self.rev = rev
        self.person = person
    }
}

public struct ServerMsgPeopleChanged: Codable, Sendable, Equatable {

    public init() {
    }
}

public struct ServerMsgNoticeChoicesChanged: Codable, Sendable, Equatable {
    public var person: String

    public init(person: String) {
        self.person = person
    }
}

public struct ServerMsgComputer: Codable, Sendable, Equatable {
    public var state: ComputerState

    public init(state: ComputerState) {
        self.state = state
    }
}

public struct ServerMsgPlan: Codable, Sendable, Equatable {
    public var account: String
    public var plan: PlanUsage

    public init(account: String, plan: PlanUsage) {
        self.account = account
        self.plan = plan
    }
}

public struct ServerMsgBackground: Codable, Sendable, Equatable {
    public var chat: String
    public var work: [BackgroundWork]

    public init(chat: String, work: [BackgroundWork]) {
        self.chat = chat
        self.work = work
    }
}

public struct ServerMsgGoal: Codable, Sendable, Equatable {
    public var chat: String
    public var goal: ChatGoal?

    public init(chat: String, goal: ChatGoal? = nil) {
        self.chat = chat
        self.goal = goal
    }
}

public struct ServerMsgWaiting: Codable, Sendable, Equatable {
    public var chat: String
    public var messages: [WaitingMessage]
    public var otherWork: Bool

    public init(chat: String, messages: [WaitingMessage], otherWork: Bool) {
        self.chat = chat
        self.messages = messages
        self.otherWork = otherWork
    }
}

public struct ServerMsgWriting: Codable, Sendable, Equatable {
    public var chat: String
    public var turn: String
    public var id: String
    public var path: String
    public var lines: UInt32
    public var text: String

    public init(chat: String, turn: String, id: String, path: String, lines: UInt32, text: String) {
        self.chat = chat
        self.turn = turn
        self.id = id
        self.path = path
        self.lines = lines
        self.text = text
    }
}

public struct ServerMsgSummingUp: Codable, Sendable, Equatable {
    public var chat: String
    public var turn: String
    public var on: Bool

    public init(chat: String, turn: String, on: Bool) {
        self.chat = chat
        self.turn = turn
        self.on = on
    }
}

public struct ServerMsgTyping: Codable, Sendable, Equatable {
    public var chat: String
    public var person: Person
    public var on: Bool

    public init(chat: String, person: Person, on: Bool) {
        self.chat = chat
        self.person = person
        self.on = on
    }
}

public struct ServerMsgChatsRead: Codable, Sendable, Equatable {
    public var person: String
    public var reads: [ChatRead]

    public init(person: String, reads: [ChatRead]) {
        self.person = person
        self.reads = reads
    }
}

/// From the server to a client, over the WebSocket.
public enum ServerMsg: Codable, Sendable, Equatable {
    /// The first message after `subscribe`: the `rev` of the last change it sends this client now (or `since`, when
    /// none), so a client knows when it has caught up. The changes after `since` follow, then the live stream. A
    /// client drops its live turn when it gets `hello`, since a snapshot follows.
    case hello(ServerMsgHello)
    /// A saved message, new or changed. `about` says what the answer that ends a turn is news of, a routine's run or
    /// the person's own words: the chat alone does not tell, as they may write in it while a run goes on. `hushed` says
    /// a bot's message is no news for the person, so no notice is made of it: it is for another bot, a trial's, or not
    /// yet the end of the work.
    case message(ServerMsgMessage)
    /// A turn started; carries no `rev`.
    case turnStarted(ServerMsgTurnStarted)
    /// Text added to the turn; carries no `rev`.
    case delta(ServerMsgDelta)
    /// Words added to what the bot thinks before it answers or acts; carries no `rev`. When the turn's last part
    /// is an open `thought` they are added to it, otherwise a new one starts at `at`. The next `delta` or `tool`
    /// closes it.
    case thought(ServerMsgThought)
    /// A tool call of the turn started or ended, or the bot said what it does with it; carries no `rev`.
    case tool(ServerMsgTool)
    /// A message was saved while the turn ran, and stands after what the turn wrote until then: its place is put in the
    /// turn's parts by [`turn_parts::place`]. Follows the message; carries no `rev`.
    case turnPlaced(ServerMsgTurnPlaced)
    /// To a client that connects while a turn runs: the parts written so far, in order.
    case turnSnapshot(ServerMsgTurnSnapshot)
    /// A bot, new or changed (an archived bot has `archived: true`).
    case bot(ServerMsgBot)
    /// A group of the sidebar, new or changed.
    case group(ServerMsgGroup)
    /// A group was removed; its bots are ungrouped (a `bot` event follows for each).
    case groupDeleted(ServerMsgGroupDeleted)
    /// A chat, new or changed.
    case chat(ServerMsgChat)
    /// A routine, new or changed (also after each run: its last and next run).
    case routine(ServerMsgRoutine)
    case routineDeleted(ServerMsgRoutineDeleted)
    /// A bot is no longer shared with the person; their chats with it stay, to read.
    case botUnshared(ServerMsgBotUnshared)
    /// A card, new or changed: shown, answered, closed. Its turn has a `card` part where it shows.
    case card(ServerMsgCard)
    /// Where `person` keeps these bots in their sidebar, changed; only that person is sent it.
    case places(ServerMsgPlaces)
    /// `person` deleted these chats, with their messages, cards and files; only that person is sent it.
    case chatsDeleted(ServerMsgChatsDeleted)
    /// A task of `person`'s board, new or changed; only that person is sent it.
    case task(ServerMsgTask)
    case taskDeleted(ServerMsgTaskDeleted)
    /// Messages of `chat` were deleted, or taken back with all that came after them.
    case messagesDeleted(ServerMsgMessagesDeleted)
    /// The skills bots proposed to `person` changed (one came, or one was answered); only that person is sent it. A
    /// client reads `GET /api/skill-suggestions` again.
    case skillSuggestionsChanged(ServerMsgSkillSuggestionsChanged)
    /// The changes suggested to the instructions of a bot changed (one came, or one was answered); only `person`, whose
    /// they are, is sent it. A client reads `GET /api/instruction-suggestions` again.
    case instructionSuggestionsChanged(ServerMsgInstructionSuggestionsChanged)
    /// The notes suggested to `person` from their bots' finished work changed; only they are sent it. A client reads
    /// `GET /api/note-suggestions` again.
    case noteSuggestionsChanged(ServerMsgNoteSuggestionsChanged)
    /// The GitHub repositories on `person`'s board, or how reading them goes, changed; only they are sent it. A client
    /// that shows them reads `GET /api/bots/{bot}/github-repos` again.
    case githubReposChanged(ServerMsgGithubReposChanged)
    /// The cases of `bot`, or how `person`'s last run of them goes, changed; only `person` is sent it. A client that
    /// shows them reads `GET /api/bots/{bot}/cases` again.
    case behaviourCasesChanged(ServerMsgBehaviourCasesChanged)
    /// A connection of `person` changed where no request of theirs could hear it, as when a sign-in finishes in the
    /// browser; only that person is sent it. A client that shows the connections reads `GET /api/connections` again.
    case connectionsChanged(ServerMsgConnectionsChanged)
    /// The name, profile or picture of `person` changed, on another of their devices as likely as on this one; only
    /// that person is sent it. A client that shows them reads `GET /api/profile` again.
    case profileChanged(ServerMsgProfileChanged)
    /// Who is on the server changed: someone joined, left, or has another role or name; carries no `rev`, so a client
    /// from before it does not wait for a change it cannot read. A client that shows the people reads `GET /api/people`
    /// again, also on `hello`, as one sent while it was away is not sent again.
    case peopleChanged(ServerMsgPeopleChanged)
    /// What `person` hears of changed, on another of their devices as likely as on this one; carries no `rev`, as
    /// `people.changed`, and only that person is sent it. A client that goes by the choices reads `GET /api/push` again,
    /// also when it connects.
    case noticeChoicesChanged(ServerMsgNoticeChoicesChanged)
    /// A bot's computer changed: it woke, slept, a person took or gave back its mouse and keyboard, or the bot began
    /// or ended a step on it; carries no `rev`. Only the bot's owner is sent it.
    case computer(ServerMsgComputer)
    /// How much of a subscription's usage limits is used, newly heard; carries no `rev`. `account` is a Claude
    /// account's id from `GET /api/accounts` (`default` for the server's own sign-in), `antigravity` or `codex` for the
    /// bots' logins, sent to everyone as every bot on it runs against it; or `opencode-go:<person>` for a person's
    /// OpenCode Go key, sent to that person alone. A client that connects is sent the last one of each it may see.
    case plan(ServerMsgPlan)
    /// The work a chat's bot left running in the background, whole each time it changes and empty once none runs;
    /// carries no `rev`. A client that connects is sent every chat's, after `hello`, which clears what it kept.
    case background(ServerMsgBackground)
    /// The goal a chat's bot goes on toward by itself, whole each time it changes and none once it ended; carries no
    /// `rev`. A client that connects is sent every chat's, after `hello`, which clears what it kept.
    case goal(ServerMsgGoal)
    /// The messages people wrote in a chat that its bot has yet to read, whole each time they change and empty once none
    /// waits; carries no `rev`. `other_work` says that the turn they wait behind does work of its own (a routine's run, a
    /// task, another bot's question), which reading one now would cut. A client that connects is sent every chat's,
    /// after `hello`, which clears what it kept. A group chat's are not told.
    case waiting(ServerMsgWaiting)
    /// The file a running turn's call `id` is writing, now and then while the model writes it; carries no `rev` and is
    /// not sent again to a client that connects. `lines` is how many there are so far and `text` the last of them. It
    /// is over when that call ends, another begins or the turn ends.
    case writing(ServerMsgWriting)
    /// The bot of a running turn sums the conversation up to make room, or with `on: false` is done with it; carries no
    /// `rev`. It writes nothing meanwhile, for a minute or two in a long chat, so a client says what it waits for. It is
    /// over as well once the bot writes, thinks or takes a new step, or the turn ends; a step taken before may still end
    /// meanwhile. It is sent again after each snapshot of the turn that comes meanwhile.
    case summingUp(ServerMsgSummingUp)
    /// `person` is writing in `chat`, or with `on: false` stopped without sending; carries no `rev`, and the others who
    /// read the chat are sent it. It is sent again every few seconds while they write, so a client shows it for six
    /// seconds after the last one, and no longer once a message of theirs comes: nothing says that an app was closed
    /// half way through a sentence. A client that connects is not told who was writing.
    case typing(ServerMsgTyping)
    /// How far `person` has read these chats, on whichever of their devices; only that person is sent it. It carries no
    /// `rev`, so a client from before it does not wait for a change it cannot read. A client that connects is sent all
    /// of theirs, after the changes since it was last there; a time earlier than the one it knows changes nothing.
    case chatsRead(ServerMsgChatsRead)
    /// A `type` this app does not know yet.
    case unknown(String)

    private enum TagKey: String, CodingKey { case tag = "type" }

    public init(from decoder: any Decoder) throws {
        let tag = try decoder.container(keyedBy: TagKey.self).decode(String.self, forKey: .tag)
        switch tag {
        case "hello": self = .hello(try ServerMsgHello(from: decoder))
        case "message": self = .message(try ServerMsgMessage(from: decoder))
        case "turn.started": self = .turnStarted(try ServerMsgTurnStarted(from: decoder))
        case "delta": self = .delta(try ServerMsgDelta(from: decoder))
        case "thought": self = .thought(try ServerMsgThought(from: decoder))
        case "tool": self = .tool(try ServerMsgTool(from: decoder))
        case "turn.placed": self = .turnPlaced(try ServerMsgTurnPlaced(from: decoder))
        case "turn.snapshot": self = .turnSnapshot(try ServerMsgTurnSnapshot(from: decoder))
        case "bot": self = .bot(try ServerMsgBot(from: decoder))
        case "group": self = .group(try ServerMsgGroup(from: decoder))
        case "group.deleted": self = .groupDeleted(try ServerMsgGroupDeleted(from: decoder))
        case "chat": self = .chat(try ServerMsgChat(from: decoder))
        case "routine": self = .routine(try ServerMsgRoutine(from: decoder))
        case "routine.deleted": self = .routineDeleted(try ServerMsgRoutineDeleted(from: decoder))
        case "bot.unshared": self = .botUnshared(try ServerMsgBotUnshared(from: decoder))
        case "card": self = .card(try ServerMsgCard(from: decoder))
        case "places": self = .places(try ServerMsgPlaces(from: decoder))
        case "chats.deleted": self = .chatsDeleted(try ServerMsgChatsDeleted(from: decoder))
        case "task": self = .task(try ServerMsgTask(from: decoder))
        case "task.deleted": self = .taskDeleted(try ServerMsgTaskDeleted(from: decoder))
        case "messages.deleted": self = .messagesDeleted(try ServerMsgMessagesDeleted(from: decoder))
        case "skill_suggestions.changed": self = .skillSuggestionsChanged(try ServerMsgSkillSuggestionsChanged(from: decoder))
        case "instruction_suggestions.changed": self = .instructionSuggestionsChanged(try ServerMsgInstructionSuggestionsChanged(from: decoder))
        case "note_suggestions.changed": self = .noteSuggestionsChanged(try ServerMsgNoteSuggestionsChanged(from: decoder))
        case "github_repos.changed": self = .githubReposChanged(try ServerMsgGithubReposChanged(from: decoder))
        case "behaviour_cases.changed": self = .behaviourCasesChanged(try ServerMsgBehaviourCasesChanged(from: decoder))
        case "connections.changed": self = .connectionsChanged(try ServerMsgConnectionsChanged(from: decoder))
        case "profile.changed": self = .profileChanged(try ServerMsgProfileChanged(from: decoder))
        case "people.changed": self = .peopleChanged(try ServerMsgPeopleChanged(from: decoder))
        case "notice_choices.changed": self = .noticeChoicesChanged(try ServerMsgNoticeChoicesChanged(from: decoder))
        case "computer": self = .computer(try ServerMsgComputer(from: decoder))
        case "plan": self = .plan(try ServerMsgPlan(from: decoder))
        case "background": self = .background(try ServerMsgBackground(from: decoder))
        case "goal": self = .goal(try ServerMsgGoal(from: decoder))
        case "waiting": self = .waiting(try ServerMsgWaiting(from: decoder))
        case "writing": self = .writing(try ServerMsgWriting(from: decoder))
        case "summing_up": self = .summingUp(try ServerMsgSummingUp(from: decoder))
        case "typing": self = .typing(try ServerMsgTyping(from: decoder))
        case "chats.read": self = .chatsRead(try ServerMsgChatsRead(from: decoder))
        default: self = .unknown(tag)
        }
    }

    public func encode(to encoder: any Encoder) throws {
        var c = encoder.container(keyedBy: TagKey.self)
        switch self {
        case .hello(let v): try c.encode("hello", forKey: .tag); try v.encode(to: encoder)
        case .message(let v): try c.encode("message", forKey: .tag); try v.encode(to: encoder)
        case .turnStarted(let v): try c.encode("turn.started", forKey: .tag); try v.encode(to: encoder)
        case .delta(let v): try c.encode("delta", forKey: .tag); try v.encode(to: encoder)
        case .thought(let v): try c.encode("thought", forKey: .tag); try v.encode(to: encoder)
        case .tool(let v): try c.encode("tool", forKey: .tag); try v.encode(to: encoder)
        case .turnPlaced(let v): try c.encode("turn.placed", forKey: .tag); try v.encode(to: encoder)
        case .turnSnapshot(let v): try c.encode("turn.snapshot", forKey: .tag); try v.encode(to: encoder)
        case .bot(let v): try c.encode("bot", forKey: .tag); try v.encode(to: encoder)
        case .group(let v): try c.encode("group", forKey: .tag); try v.encode(to: encoder)
        case .groupDeleted(let v): try c.encode("group.deleted", forKey: .tag); try v.encode(to: encoder)
        case .chat(let v): try c.encode("chat", forKey: .tag); try v.encode(to: encoder)
        case .routine(let v): try c.encode("routine", forKey: .tag); try v.encode(to: encoder)
        case .routineDeleted(let v): try c.encode("routine.deleted", forKey: .tag); try v.encode(to: encoder)
        case .botUnshared(let v): try c.encode("bot.unshared", forKey: .tag); try v.encode(to: encoder)
        case .card(let v): try c.encode("card", forKey: .tag); try v.encode(to: encoder)
        case .places(let v): try c.encode("places", forKey: .tag); try v.encode(to: encoder)
        case .chatsDeleted(let v): try c.encode("chats.deleted", forKey: .tag); try v.encode(to: encoder)
        case .task(let v): try c.encode("task", forKey: .tag); try v.encode(to: encoder)
        case .taskDeleted(let v): try c.encode("task.deleted", forKey: .tag); try v.encode(to: encoder)
        case .messagesDeleted(let v): try c.encode("messages.deleted", forKey: .tag); try v.encode(to: encoder)
        case .skillSuggestionsChanged(let v): try c.encode("skill_suggestions.changed", forKey: .tag); try v.encode(to: encoder)
        case .instructionSuggestionsChanged(let v): try c.encode("instruction_suggestions.changed", forKey: .tag); try v.encode(to: encoder)
        case .noteSuggestionsChanged(let v): try c.encode("note_suggestions.changed", forKey: .tag); try v.encode(to: encoder)
        case .githubReposChanged(let v): try c.encode("github_repos.changed", forKey: .tag); try v.encode(to: encoder)
        case .behaviourCasesChanged(let v): try c.encode("behaviour_cases.changed", forKey: .tag); try v.encode(to: encoder)
        case .connectionsChanged(let v): try c.encode("connections.changed", forKey: .tag); try v.encode(to: encoder)
        case .profileChanged(let v): try c.encode("profile.changed", forKey: .tag); try v.encode(to: encoder)
        case .peopleChanged(let v): try c.encode("people.changed", forKey: .tag); try v.encode(to: encoder)
        case .noticeChoicesChanged(let v): try c.encode("notice_choices.changed", forKey: .tag); try v.encode(to: encoder)
        case .computer(let v): try c.encode("computer", forKey: .tag); try v.encode(to: encoder)
        case .plan(let v): try c.encode("plan", forKey: .tag); try v.encode(to: encoder)
        case .background(let v): try c.encode("background", forKey: .tag); try v.encode(to: encoder)
        case .goal(let v): try c.encode("goal", forKey: .tag); try v.encode(to: encoder)
        case .waiting(let v): try c.encode("waiting", forKey: .tag); try v.encode(to: encoder)
        case .writing(let v): try c.encode("writing", forKey: .tag); try v.encode(to: encoder)
        case .summingUp(let v): try c.encode("summing_up", forKey: .tag); try v.encode(to: encoder)
        case .typing(let v): try c.encode("typing", forKey: .tag); try v.encode(to: encoder)
        case .chatsRead(let v): try c.encode("chats.read", forKey: .tag); try v.encode(to: encoder)
        case .unknown(let t): try c.encode(t, forKey: .tag)
        }
    }
}

/// A message of a chat, as saved.
public struct ChatMessage: Codable, Sendable, Equatable {
    public var id: String
    public var chat: String
    public var author: Author
    /// Text and tool calls in the order they were written. A person's message has one text part.
    public var parts: [Part]
    /// Unix milliseconds.
    public var createdAt: Int64
    /// The turn that wrote a bot message; none for a person's message.
    public var turn: String?
    /// The id the sending client gave a person's message, so it can match its own pending copy.
    public var clientNonce: String?
    public var status: MessageStatus
    /// Why a turn failed, in words for a person.
    public var error: String?
    /// The emoji the other side put on the message: the chat's person on a bot's message, the bot on the person's;
    /// none when nobody reacted.
    public var reaction: String?
    /// The bot's message a person's message answers, as it read when they answered.
    public var replyTo: Quoted?
    /// What happened in the chat, for a message that tells of it rather than says something: a client draws it as a
    /// line between the messages. Its text parts say the same in words, for a client that does not know the event.
    public var event: ChatEvent?

    public init(id: String, chat: String, author: Author, parts: [Part], createdAt: Int64, turn: String? = nil, clientNonce: String? = nil, status: MessageStatus, error: String? = nil, reaction: String? = nil, replyTo: Quoted? = nil, event: ChatEvent? = nil) {
        self.id = id
        self.chat = chat
        self.author = author
        self.parts = parts
        self.createdAt = createdAt
        self.turn = turn
        self.clientNonce = clientNonce
        self.status = status
        self.error = error
        self.reaction = reaction
        self.replyTo = replyTo
        self.event = event
    }
}

public struct AuthorPerson: Codable, Sendable, Equatable {
    public var id: String
    public var name: String

    public init(id: String, name: String) {
        self.id = id
        self.name = name
    }
}

public struct AuthorBot: Codable, Sendable, Equatable {
    public var id: String
    public var name: String

    public init(id: String, name: String) {
        self.id = id
        self.name = name
    }
}

public struct AuthorSystem: Codable, Sendable, Equatable {

    public init() {
    }
}

/// Who wrote a message.
public enum Author: Codable, Sendable, Equatable {
    case person(AuthorPerson)
    case bot(AuthorBot)
    /// The server itself, in a group chat: it says why bots stopped handing work to each other.
    case system(AuthorSystem)
    /// A `kind` this app does not know yet.
    case unknown(String)

    private enum TagKey: String, CodingKey { case tag = "kind" }

    public init(from decoder: any Decoder) throws {
        let tag = try decoder.container(keyedBy: TagKey.self).decode(String.self, forKey: .tag)
        switch tag {
        case "person": self = .person(try AuthorPerson(from: decoder))
        case "bot": self = .bot(try AuthorBot(from: decoder))
        case "system": self = .system(try AuthorSystem(from: decoder))
        default: self = .unknown(tag)
        }
    }

    public func encode(to encoder: any Encoder) throws {
        var c = encoder.container(keyedBy: TagKey.self)
        switch self {
        case .person(let v): try c.encode("person", forKey: .tag); try v.encode(to: encoder)
        case .bot(let v): try c.encode("bot", forKey: .tag); try v.encode(to: encoder)
        case .system(let v): try c.encode("system", forKey: .tag); try v.encode(to: encoder)
        case .unknown(let t): try c.encode(t, forKey: .tag)
        }
    }
}

public struct PartText: Codable, Sendable, Equatable {
    public var text: String

    public init(text: String) {
        self.text = text
    }
}

public struct PartTool: Codable, Sendable, Equatable {
    public var id: String
    public var name: String
    public var status: ToolStatus
    /// What the bot said it does with the call, in its own words, when it said so.
    public var title: String?
    /// Why the call failed, in its tool's words and shortened, when it failed and the tool said why.
    public var error: String?

    public init(id: String, name: String, status: ToolStatus, title: String? = nil, error: String? = nil) {
        self.id = id
        self.name = name
        self.status = status
        self.title = title
        self.error = error
    }
}

public struct PartThought: Codable, Sendable, Equatable {
    public var text: String
    public var startedAt: Int64
    public var endedAt: Int64?

    public init(text: String, startedAt: Int64, endedAt: Int64? = nil) {
        self.text = text
        self.startedAt = startedAt
        self.endedAt = endedAt
    }
}

public struct PartFile: Codable, Sendable, Equatable {
    public var id: String
    public var name: String
    public var mime: String
    public var size: UInt64

    public init(id: String, name: String, mime: String, size: UInt64) {
        self.id = id
        self.name = name
        self.mime = mime
        self.size = size
    }
}

public struct PartCard: Codable, Sendable, Equatable {
    public var id: String

    public init(id: String) {
        self.id = id
    }
}

public struct PartMessage: Codable, Sendable, Equatable {
    public var id: String

    public init(id: String) {
        self.id = id
    }
}

public struct PartReplies: Codable, Sendable, Equatable {
    public var options: [String]

    public init(options: [String]) {
        self.options = options
    }
}

public struct PartProof: Codable, Sendable, Equatable {
    public var items: [ProofItem]
    public var more: UInt32?
    public var goal: ProofGoal?

    public init(items: [ProofItem], more: UInt32? = nil, goal: ProofGoal? = nil) {
        self.items = items
        self.more = more
        self.goal = goal
    }
}

/// A part of a message or of a running turn.
public enum Part: Codable, Sendable, Equatable {
    case text(PartText)
    case tool(PartTool)
    /// What the bot thought before it went on, kept apart from its answer: other bots and search read only the
    /// `text` parts. Times are milliseconds since the epoch; `endedAt` is missing while the bot still writes it.
    case thought(PartThought)
    /// A file sent with the message; `GET /api/files/{id}` gives it.
    case file(PartFile)
    /// Where a card of the turn shows; the `card` event carries it.
    case card(PartCard)
    /// Where a message saved while the turn ran stands in it, by its id: the parts before were there when it came, the
    /// parts after came later. A client draws the message at that place; one it does not have changes nothing.
    case message(PartMessage)
    /// Short answers the bot offers under its reply (`quick_replies`): while its message is the chat's last, each is
    /// a button that sends those words as the person's next message.
    case replies(PartReplies)
    /// What the turn did, as the server saw it ([`proof`]), shown as one quiet line under the answer; other bots and
    /// search do not read it. `more` counts what did not fit.
    case proof(PartProof)
    /// A `kind` this app does not know yet.
    case unknown(String)

    private enum TagKey: String, CodingKey { case tag = "kind" }

    public init(from decoder: any Decoder) throws {
        let tag = try decoder.container(keyedBy: TagKey.self).decode(String.self, forKey: .tag)
        switch tag {
        case "text": self = .text(try PartText(from: decoder))
        case "tool": self = .tool(try PartTool(from: decoder))
        case "thought": self = .thought(try PartThought(from: decoder))
        case "file": self = .file(try PartFile(from: decoder))
        case "card": self = .card(try PartCard(from: decoder))
        case "message": self = .message(try PartMessage(from: decoder))
        case "replies": self = .replies(try PartReplies(from: decoder))
        case "proof": self = .proof(try PartProof(from: decoder))
        default: self = .unknown(tag)
        }
    }

    public func encode(to encoder: any Encoder) throws {
        var c = encoder.container(keyedBy: TagKey.self)
        switch self {
        case .text(let v): try c.encode("text", forKey: .tag); try v.encode(to: encoder)
        case .tool(let v): try c.encode("tool", forKey: .tag); try v.encode(to: encoder)
        case .thought(let v): try c.encode("thought", forKey: .tag); try v.encode(to: encoder)
        case .file(let v): try c.encode("file", forKey: .tag); try v.encode(to: encoder)
        case .card(let v): try c.encode("card", forKey: .tag); try v.encode(to: encoder)
        case .message(let v): try c.encode("message", forKey: .tag); try v.encode(to: encoder)
        case .replies(let v): try c.encode("replies", forKey: .tag); try v.encode(to: encoder)
        case .proof(let v): try c.encode("proof", forKey: .tag); try v.encode(to: encoder)
        case .unknown(let t): try c.encode(t, forKey: .tag)
        }
    }
}

public enum ToolStatus: Codable, Sendable, Equatable {
    case running
    case completed
    case failed
    /// A value this app does not know yet.
    case unknown(String)

    public init(from decoder: any Decoder) throws {
        let s = try decoder.singleValueContainer().decode(String.self)
        switch s {
        case "running": self = .running
        case "completed": self = .completed
        case "failed": self = .failed
        default: self = .unknown(s)
        }
    }

    public func encode(to encoder: any Encoder) throws {
        var c = encoder.singleValueContainer()
        switch self {
        case .running: try c.encode("running")
        case .completed: try c.encode("completed")
        case .failed: try c.encode("failed")
        case .unknown(let s): try c.encode(s)
        }
    }
}

/// One thing a turn did.
public struct ProofItem: Codable, Sendable, Equatable {
    public var kind: ProofKind
    public var text: String

    public init(kind: ProofKind, text: String) {
        self.kind = kind
        self.text = text
    }
}

/// The kind of thing a turn did. Each app draws its own mark for it, so the line needs no words of any language.
public enum ProofKind: Codable, Sendable, Equatable {
    case file
    case task
    case routine
    case mail
    case action
    /// A value this app does not know yet.
    case unknown(String)

    public init(from decoder: any Decoder) throws {
        let s = try decoder.singleValueContainer().decode(String.self)
        switch s {
        case "file": self = .file
        case "task": self = .task
        case "routine": self = .routine
        case "mail": self = .mail
        case "action": self = .action
        default: self = .unknown(s)
        }
    }

    public func encode(to encoder: any Encoder) throws {
        var c = encoder.singleValueContainer()
        switch self {
        case .file: try c.encode("file")
        case .task: try c.encode("task")
        case .routine: try c.encode("routine")
        case .mail: try c.encode("mail")
        case .action: try c.encode("action")
        case .unknown(let s): try c.encode(s)
        }
    }
}

/// The goal a bot set for work of several steps (`set_goal`), and how its checks stood when the turn ended.
public struct ProofGoal: Codable, Sendable, Equatable {
    /// In the bot's words.
    public var text: String
    public var checks: [ProofCheck]

    public init(text: String, checks: [ProofCheck]) {
        self.text = text
        self.checks = checks
    }
}

/// A check of a goal: something the server can see, as the bot named it (`a task`, `report.md`), and whether it saw it.
public struct ProofCheck: Codable, Sendable, Equatable {
    public var kind: ProofKind
    /// What it waits for: a file's path, or nothing when any of its kind will do.
    public var text: String?
    public var met: Bool

    public init(kind: ProofKind, text: String? = nil, met: Bool) {
        self.kind = kind
        self.text = text
        self.met = met
    }
}

/// How the turn that wrote a message ended. A person's message is always `done`.
public enum MessageStatus: Codable, Sendable, Equatable {
    case done
    case failed
    case stopped
    case interrupted
    /// A value this app does not know yet.
    case unknown(String)

    public init(from decoder: any Decoder) throws {
        let s = try decoder.singleValueContainer().decode(String.self)
        switch s {
        case "done": self = .done
        case "failed": self = .failed
        case "stopped": self = .stopped
        case "interrupted": self = .interrupted
        default: self = .unknown(s)
        }
    }

    public func encode(to encoder: any Encoder) throws {
        var c = encoder.singleValueContainer()
        switch self {
        case .done: try c.encode("done")
        case .failed: try c.encode("failed")
        case .stopped: try c.encode("stopped")
        case .interrupted: try c.encode("interrupted")
        case .unknown(let s): try c.encode(s)
        }
    }
}

/// Another message named by this one: its id and the start of its words.
public struct Quoted: Codable, Sendable, Equatable {
    public var id: String
    public var text: String

    public init(id: String, text: String) {
        self.id = id
        self.text = text
    }
}

public struct ChatEventRoutineRun: Codable, Sendable, Equatable {
    public var routine: String
    public var run: String
    public var name: String

    public init(routine: String, run: String, name: String) {
        self.routine = routine
        self.run = run
        self.name = name
    }
}

public struct ChatEventRoutine: Codable, Sendable, Equatable {
    public var routine: String
    public var name: String
    public var change: RoutineChange

    public init(routine: String, name: String, change: RoutineChange) {
        self.routine = routine
        self.name = name
        self.change = change
    }
}

public struct ChatEventBotMessage: Codable, Sendable, Equatable {
    public var bot: String
    public var chat: String
    public var sent: Bool

    public init(bot: String, chat: String, sent: Bool) {
        self.bot = bot
        self.chat = chat
        self.sent = sent
    }
}

/// Something that happened in a chat, which a client shows as a line between the messages.
public enum ChatEvent: Codable, Sendable, Equatable {
    /// A run of a routine started here; the message holds the run's instructions and is the person's, since the
    /// person set the routine up. The run's answer is the bot message after it.
    case routineRun(ChatEventRoutineRun)
    /// The chat's bot made, changed or deleted one of its routines.
    case routine(ChatEventRoutine)
    /// The chat's bot wrote to another bot (`sent`), or another bot wrote to it or answered it. `chat` is where the two
    /// bots talk, which the person may read.
    case botMessage(ChatEventBotMessage)
    /// A `kind` this app does not know yet.
    case unknown(String)

    private enum TagKey: String, CodingKey { case tag = "kind" }

    public init(from decoder: any Decoder) throws {
        let tag = try decoder.container(keyedBy: TagKey.self).decode(String.self, forKey: .tag)
        switch tag {
        case "routineRun": self = .routineRun(try ChatEventRoutineRun(from: decoder))
        case "routine": self = .routine(try ChatEventRoutine(from: decoder))
        case "botMessage": self = .botMessage(try ChatEventBotMessage(from: decoder))
        default: self = .unknown(tag)
        }
    }

    public func encode(to encoder: any Encoder) throws {
        var c = encoder.container(keyedBy: TagKey.self)
        switch self {
        case .routineRun(let v): try c.encode("routineRun", forKey: .tag); try v.encode(to: encoder)
        case .routine(let v): try c.encode("routine", forKey: .tag); try v.encode(to: encoder)
        case .botMessage(let v): try c.encode("botMessage", forKey: .tag); try v.encode(to: encoder)
        case .unknown(let t): try c.encode(t, forKey: .tag)
        }
    }
}

public enum RoutineChange: Codable, Sendable, Equatable {
    case created
    case updated
    case deleted
    case stopped
    /// A value this app does not know yet.
    case unknown(String)

    public init(from decoder: any Decoder) throws {
        let s = try decoder.singleValueContainer().decode(String.self)
        switch s {
        case "created": self = .created
        case "updated": self = .updated
        case "deleted": self = .deleted
        case "stopped": self = .stopped
        default: self = .unknown(s)
        }
    }

    public func encode(to encoder: any Encoder) throws {
        var c = encoder.singleValueContainer()
        switch self {
        case .created: try c.encode("created")
        case .updated: try c.encode("updated")
        case .deleted: try c.encode("deleted")
        case .stopped: try c.encode("stopped")
        case .unknown(let s): try c.encode(s)
        }
    }
}

/// What a notice is about, for a person to choose which they hear of.
public enum NoticeKind: Codable, Sendable, Equatable {
    case question
    case approval
    case error
    case routine
    case reply
    /// A value this app does not know yet.
    case unknown(String)

    public init(from decoder: any Decoder) throws {
        let s = try decoder.singleValueContainer().decode(String.self)
        switch s {
        case "question": self = .question
        case "approval": self = .approval
        case "error": self = .error
        case "routine": self = .routine
        case "reply": self = .reply
        default: self = .unknown(s)
        }
    }

    public func encode(to encoder: any Encoder) throws {
        var c = encoder.singleValueContainer()
        switch self {
        case .question: try c.encode("question")
        case .approval: try c.encode("approval")
        case .error: try c.encode("error")
        case .routine: try c.encode("routine")
        case .reply: try c.encode("reply")
        case .unknown(let s): try c.encode(s)
        }
    }
}

public struct Bot: Codable, Sendable, Equatable {
    public var id: String
    public var name: String
    /// The sidebar group; none for an ungrouped bot. Its owner's folder is told to the owner only; a team space, to
    /// everyone who sees the bot.
    public var group: String?
    /// An emoji or short text drawn as the bot's avatar.
    public var avatar: String?
    /// The colour under its avatar, `#rrggbb`; without one, clients pick one from its id.
    public var color: String?
    /// A line saying what the bot does.
    public var description: String?
    /// Added to the agent's system prompt.
    public var instructions: String?
    /// The model; the engine's default when none.
    public var model: String?
    /// How hard the model thinks, one of [`EFFORTS`]; the model's own default when none.
    public var effort: String?
    /// `claude`, `codezal`, `codex` or `script`.
    public var engine: String?
    public var archived: Bool?
    /// A second model that looks at a step waiting on the person's yes: `claude` for Claude's small model; none
    /// for no reviewer.
    public var reviewer: String?
    /// Paused by its owner: it starts no turn and runs no routine until resumed.
    public var paused: Bool?
    /// The bot has a browser of its own to open pages with, driven by the server.
    public var browser: Bool?
    /// The bot has a computer of its own to run commands in, a container the server keeps for it.
    public var computer: Bool?
    /// The image its computer is made from, when the owner chose one other than the server's default.
    public var computerImage: String?
    /// The folder on the server's computer the bot works in, in its owner's own chats; its own folder when none. Given
    /// only to the owner.
    public var projectDir: String?
    /// Folders it reads but changes nothing in, though they lie in a folder it writes in (full paths). Given only to
    /// the owner.
    public var lockedDirs: [String]?
    /// Whether its agent stays in its folders in its owner's own chats too. Without it a bot with full access reaches
    /// the whole computer there, as its owner's own tool; in other people's chats it always stays in its folders.
    public var folderOnly: Bool?
    /// The voice its replies are read aloud in, as the reading device names it (macOS `say -v`); none, or one the
    /// device does not have, reads in the device's voice for the app's language.
    public var voice: String?
    /// The document its instructions come from; none when they are written on its page.
    public var instructionsDoc: InstructionsDoc?
    /// `ask` when the bot asks its person before a step (an approval card), `auto` when its approval model decides
    /// first and asks only when in doubt, `plan` when it shows a plan first; none when it has full access.
    public var approval: String?
    /// What the bot does without asking in `ask` mode: tool names, and `Bash(command words)` for a command.
    public var allowRules: [String]?
    /// What the bot always asks about in `ask` mode, even when an allow rule is broader; it wins.
    public var askRules: [String]?
    /// What the bot is never let do in `ask` mode: refused without a card, before the other two lists are read.
    public var blockRules: [String]?
    /// The server-wide AI account a Claude bot runs on (an id from `GET /api/accounts`); none for the server's own
    /// sign-in.
    public var account: String?
    /// Accounts it moves to, in this order, when its own hits a limit; at most five. `default` names the server's
    /// own sign-in.
    public var backupAccounts: [String]?
    /// How much of its account's plan is left, in percent, when the bot moves to the next of its backup accounts,
    /// rather than waiting for the limit to stop it; none to move only at the limit.
    public var backupAtLeft: Int64?
    /// Where its browser keeps its sign-ins: [`OWN_BROWSER_PROFILE`] for a profile of its own, the id of one of its
    /// owner's [`BrowserProfile`]s, or none for the owner's shared profile, which their other bots on it share.
    public var browserProfile: String?
    /// The person whose bot it is; someone else's for a bot shared with the person.
    public var owner: String?
    /// Who else may use it, besides the owner.
    public var shares: [BotShare]?
    /// The person's assistant, the one bot everyone has: it is not archived, shared or put in a folder, and stays
    /// among the pinned.
    public var assistant: Bool?

    public init(id: String, name: String, group: String? = nil, avatar: String? = nil, color: String? = nil, description: String? = nil, instructions: String? = nil, model: String? = nil, effort: String? = nil, engine: String? = nil, archived: Bool? = nil, reviewer: String? = nil, paused: Bool? = nil, browser: Bool? = nil, computer: Bool? = nil, computerImage: String? = nil, projectDir: String? = nil, lockedDirs: [String]? = nil, folderOnly: Bool? = nil, voice: String? = nil, instructionsDoc: InstructionsDoc? = nil, approval: String? = nil, allowRules: [String]? = nil, askRules: [String]? = nil, blockRules: [String]? = nil, account: String? = nil, backupAccounts: [String]? = nil, backupAtLeft: Int64? = nil, browserProfile: String? = nil, owner: String? = nil, shares: [BotShare]? = nil, assistant: Bool? = nil) {
        self.id = id
        self.name = name
        self.group = group
        self.avatar = avatar
        self.color = color
        self.description = description
        self.instructions = instructions
        self.model = model
        self.effort = effort
        self.engine = engine
        self.archived = archived
        self.reviewer = reviewer
        self.paused = paused
        self.browser = browser
        self.computer = computer
        self.computerImage = computerImage
        self.projectDir = projectDir
        self.lockedDirs = lockedDirs
        self.folderOnly = folderOnly
        self.voice = voice
        self.instructionsDoc = instructionsDoc
        self.approval = approval
        self.allowRules = allowRules
        self.askRules = askRules
        self.blockRules = blockRules
        self.account = account
        self.backupAccounts = backupAccounts
        self.backupAtLeft = backupAtLeft
        self.browserProfile = browserProfile
        self.owner = owner
        self.shares = shares
        self.assistant = assistant
    }
}

/// A document at an address that a bot's instructions come from. The server reads it once a day; text that differs
/// from the instructions waits for a yes before the bot follows it, so a change made at the address does not reach
/// the bot unseen.
public struct InstructionsDoc: Codable, Sendable, Equatable {
    public var url: String
    /// When it was last read, Unix milliseconds; none before the first reading.
    public var checkedAt: Int64?
    /// Why the last reading failed, in English.
    public var error: String?
    /// The document's text when it differs from the instructions and was neither taken nor turned down.
    public var pending: String?

    public init(url: String, checkedAt: Int64? = nil, error: String? = nil, pending: String? = nil) {
        self.url = url
        self.checkedAt = checkedAt
        self.error = error
        self.pending = pending
    }
}

/// One person a bot is shared with, or everyone on the server when `person` is none.
public struct BotShare: Codable, Sendable, Equatable {
    public var person: String?
    public var level: ShareLevel

    public init(person: String? = nil, level: ShareLevel) {
        self.person = person
        self.level = level
    }
}

/// What a person a bot is shared with may do with it.
public enum ShareLevel: Codable, Sendable, Equatable {
    case talk
    case edit
    /// A value this app does not know yet.
    case unknown(String)

    public init(from decoder: any Decoder) throws {
        let s = try decoder.singleValueContainer().decode(String.self)
        switch s {
        case "talk": self = .talk
        case "edit": self = .edit
        default: self = .unknown(s)
        }
    }

    public func encode(to encoder: any Encoder) throws {
        var c = encoder.singleValueContainer()
        switch self {
        case .talk: try c.encode("talk")
        case .edit: try c.encode("edit")
        case .unknown(let s): try c.encode(s)
        }
    }
}

/// A group of bots in the sidebar: one person's folder, or with `kind` a team space (see [`spaces`]).
public struct Group: Codable, Sendable, Equatable {
    public var id: String
    public var name: String
    /// Groups are listed by this, smallest first.
    public var position: Int64
    /// Set on a team space: who sees it and how one gets in. None on a folder.
    public var kind: SpaceKind?
    /// A space whose members may also change its bots, not only talk with them.
    public var membersEdit: Bool?
    /// A space's members, in the order they came in.
    public var members: [String]?
    /// Those who asked to join a closed space. The owner and the admins see them all, anyone else only themselves.
    public var requests: [String]?

    public init(id: String, name: String, position: Int64, kind: SpaceKind? = nil, membersEdit: Bool? = nil, members: [String]? = nil, requests: [String]? = nil) {
        self.id = id
        self.name = name
        self.position = position
        self.kind = kind
        self.membersEdit = membersEdit
        self.members = members
        self.requests = requests
    }
}

/// Who sees a space and how one gets in.
public enum SpaceKind: Codable, Sendable, Equatable {
    case open
    case closed
    case secret
    /// A value this app does not know yet.
    case unknown(String)

    public init(from decoder: any Decoder) throws {
        let s = try decoder.singleValueContainer().decode(String.self)
        switch s {
        case "open": self = .open
        case "closed": self = .closed
        case "secret": self = .secret
        default: self = .unknown(s)
        }
    }

    public func encode(to encoder: any Encoder) throws {
        var c = encoder.singleValueContainer()
        switch self {
        case .open: try c.encode("open")
        case .closed: try c.encode("closed")
        case .secret: try c.encode("secret")
        case .unknown(let s): try c.encode(s)
        }
    }
}

public struct Chat: Codable, Sendable, Equatable {
    public var id: String
    public var title: String
    public var bot: String
    /// The turn running now, if any.
    public var runningTurn: String?
    /// Set when another bot writes to `bot` in this chat: that bot. Its messages appear as the writing bot's.
    public var fromBot: String?
    /// Set for the chat a routine runs in: the routine.
    public var routine: String?
    /// Set for the chat a task is worked on in: the task. Like a routine's, it is not among the person's own chats.
    public var task: String?
    /// Set for the chat a meeting's minutes are written in: the meeting. Clients keep such a chat apart from the
    /// person's own.
    public var meeting: String?
    /// Set for a thread's chat: the chat its bot opened the thread from. Clients keep such a chat out of the
    /// person's own and show it as a line in that chat; a thread has a running turn while its work goes on.
    public var threadOf: String?
    /// For a thread's chat: how the thread stands, so a failed or stopped one is not shown as done.
    public var threadStatus: ThreadStatus?
    /// The message pinned over the chat, one at most.
    public var pinned: Quoted?
    /// Set for a group chat: who is in it. `bot` is then only the first bot added and means nothing else.
    public var group: GroupInfo?
    /// An emoji the person put before the chat's name in their list.
    public var icon: String?
    /// Kept above the person's other chats with the bot.
    public var onTop: Bool?
    /// Until when, in milliseconds since the epoch, the chat is out of the list. Clients show it again once the
    /// time has passed; the person's next message in it brings it back at once.
    public var snoozedUntil: Int64?
    /// Put away in the archive. The person's next message in it brings it back.
    public var archived: Bool?
    /// Whether those the bot is shared with read and write here too. None while the owner has not said, as for the
    /// chat of a bot shared before there was a choice: their client asks them once.
    public var together: Bool?
    /// For such a shared chat: the person whose chat it is.
    public var owner: String?
    /// Those the bot is shared with, by id, `*` for everyone on the server: who reads the chat beside its owner when it
    /// is `together`, and who would when the owner has not said. Empty for a chat it does not concern.
    public var readers: [String]?

    public init(id: String, title: String, bot: String, runningTurn: String? = nil, fromBot: String? = nil, routine: String? = nil, task: String? = nil, meeting: String? = nil, threadOf: String? = nil, threadStatus: ThreadStatus? = nil, pinned: Quoted? = nil, group: GroupInfo? = nil, icon: String? = nil, onTop: Bool? = nil, snoozedUntil: Int64? = nil, archived: Bool? = nil, together: Bool? = nil, owner: String? = nil, readers: [String]? = nil) {
        self.id = id
        self.title = title
        self.bot = bot
        self.runningTurn = runningTurn
        self.fromBot = fromBot
        self.routine = routine
        self.task = task
        self.meeting = meeting
        self.threadOf = threadOf
        self.threadStatus = threadStatus
        self.pinned = pinned
        self.group = group
        self.icon = icon
        self.onTop = onTop
        self.snoozedUntil = snoozedUntil
        self.archived = archived
        self.together = together
        self.owner = owner
        self.readers = readers
    }
}

/// How a thread stands: `running` while its turn works, then `done` with its answer, `failed` with the reason, or
/// `stopped` when the person stopped it.
public enum ThreadStatus: Codable, Sendable, Equatable {
    case running
    case done
    case failed
    case stopped
    /// A value this app does not know yet.
    case unknown(String)

    public init(from decoder: any Decoder) throws {
        let s = try decoder.singleValueContainer().decode(String.self)
        switch s {
        case "running": self = .running
        case "done": self = .done
        case "failed": self = .failed
        case "stopped": self = .stopped
        default: self = .unknown(s)
        }
    }

    public func encode(to encoder: any Encoder) throws {
        var c = encoder.singleValueContainer()
        switch self {
        case .running: try c.encode("running")
        case .done: try c.encode("done")
        case .failed: try c.encode("failed")
        case .stopped: try c.encode("stopped")
        case .unknown(let s): try c.encode(s)
        }
    }
}

/// Who is in a group chat. Members may not be able to see the owner's bots otherwise, so the bots come with what a
/// client needs to draw them.
public struct GroupInfo: Codable, Sendable, Equatable {
    /// The person who made the chat; only they change who is in it.
    public var owner: Person
    /// The bots that answer in it, in the order they were added. Writing `@Name` picks one.
    public var bots: [GroupBot]
    /// The other people in it.
    public var people: [Person]
    /// The connections of the owner's its bots may use while others are in it; everyone in the chat sees which.
    public var connections: [GroupConnection]?
    /// What the chat is about, in its owner's words, which every bot of the chat reads with each message. Everyone in
    /// the chat sees it.
    public var brief: String?
    /// Whom a message that names no bot is offered to; every bot when none.
    public var route: GroupRoute?

    public init(owner: Person, bots: [GroupBot], people: [Person], connections: [GroupConnection]? = nil, brief: String? = nil, route: GroupRoute? = nil) {
        self.owner = owner
        self.bots = bots
        self.people = people
        self.connections = connections
        self.brief = brief
        self.route = route
    }
}

public struct Person: Codable, Sendable, Equatable {
    public var id: String
    public var name: String

    public init(id: String, name: String) {
        self.id = id
        self.name = name
    }
}

/// A bot of a group chat, as much of it as the chat's members may see.
public struct GroupBot: Codable, Sendable, Equatable {
    public var id: String
    public var name: String
    public var avatar: String?
    public var color: String?

    public init(id: String, name: String, avatar: String? = nil, color: String? = nil) {
        self.id = id
        self.name = name
        self.avatar = avatar
        self.color = color
    }
}

/// A connection open to a group chat, as much of it as the chat's members may see.
public struct GroupConnection: Codable, Sendable, Equatable {
    public var id: String
    public var name: String
    /// The catalog entry it was made from (`gmail`), for its logo.
    public var catalog: String?

    public init(id: String, name: String, catalog: String? = nil) {
        self.id = id
        self.name = name
        self.catalog = catalog
    }
}

/// `PUT /api/chats/{chat}/routing` (the chat's owner): whom a message that names no bot is offered to.
public struct GroupRoute: Codable, Sendable, Equatable {
    public var routing: GroupRouting?
    /// How many bots are offered one message at most.
    public var maxCandidates: UInt32?
    /// The bot that answers when nobody else is chosen; the last of the chat when none.
    public var lead: String?

    public init(routing: GroupRouting? = nil, maxCandidates: UInt32? = nil, lead: String? = nil) {
        self.routing = routing
        self.maxCandidates = maxCandidates
        self.lead = lead
    }
}

/// How a group chat's message that names no bot, asks not everyone and replies to no bot finds who is offered it.
public enum GroupRouting: Codable, Sendable, Equatable {
    case all
    case rules
    case model
    /// A value this app does not know yet.
    case unknown(String)

    public init(from decoder: any Decoder) throws {
        let s = try decoder.singleValueContainer().decode(String.self)
        switch s {
        case "all": self = .all
        case "rules": self = .rules
        case "model": self = .model
        default: self = .unknown(s)
        }
    }

    public func encode(to encoder: any Encoder) throws {
        var c = encoder.singleValueContainer()
        switch self {
        case .all: try c.encode("all")
        case .rules: try c.encode("rules")
        case .model: try c.encode("model")
        case .unknown(let s): try c.encode(s)
        }
    }
}

/// A prompt a bot runs on a schedule, in a chat of its own.
public struct Routine: Codable, Sendable, Equatable {
    public var id: String
    public var bot: String
    /// The chat its runs write to.
    public var chat: String
    public var name: String
    public var prompt: String
    public var schedule: Schedule
    /// An IANA time zone (`Europe/Istanbul`).
    public var timezone: String
    public var enabled: Bool
    /// Unix milliseconds; none when it is off.
    public var nextRunAt: Int64?
    public var lastRunAt: Int64?
    /// What runs after its own prompt, in order.
    public var steps: [RoutineStep]?
    public var settings: RoutineSettings?
    /// The secret part of the address that starts a run from outside (`POST /api/hooks/routines/{id}/{token}`);
    /// none when it has no such address. Only its owner is sent it.
    public var webhook: String?
    /// Where its boxes sit on the flow view, by box: `start`, `prompt` and each step's id. Only the view reads it;
    /// a box missing from it is placed after the one before.
    public var layout: [String: FlowPoint]?
    /// Notes written on its flow view for people; its bot and runs never read them.
    public var notes: [FlowNote]?
    /// Whether this is what follows the person's work, which one switch turns on (`EditMemorySettings::work_finder`).
    /// The person never made a routine, so apps show it as their assistant's doing and leave it out of the routines.
    public var followsWork: Bool?
    /// When it last looked over the person's work and finished, at its time or when asked, Unix milliseconds; only for
    /// the one that follows it. `last_run_at` holds its times alone.
    public var lookedAt: Int64?

    public init(id: String, bot: String, chat: String, name: String, prompt: String, schedule: Schedule, timezone: String, enabled: Bool, nextRunAt: Int64? = nil, lastRunAt: Int64? = nil, steps: [RoutineStep]? = nil, settings: RoutineSettings? = nil, webhook: String? = nil, layout: [String: FlowPoint]? = nil, notes: [FlowNote]? = nil, followsWork: Bool? = nil, lookedAt: Int64? = nil) {
        self.id = id
        self.bot = bot
        self.chat = chat
        self.name = name
        self.prompt = prompt
        self.schedule = schedule
        self.timezone = timezone
        self.enabled = enabled
        self.nextRunAt = nextRunAt
        self.lastRunAt = lastRunAt
        self.steps = steps
        self.settings = settings
        self.webhook = webhook
        self.layout = layout
        self.notes = notes
        self.followsWork = followsWork
        self.lookedAt = lookedAt
    }
}

public struct ScheduleHourly: Codable, Sendable, Equatable {
    public var minute: Int64

    public init(minute: Int64) {
        self.minute = minute
    }
}

public struct ScheduleDaily: Codable, Sendable, Equatable {
    public var time: String

    public init(time: String) {
        self.time = time
    }
}

public struct ScheduleWeekdays: Codable, Sendable, Equatable {
    public var time: String

    public init(time: String) {
        self.time = time
    }
}

public struct ScheduleWeekly: Codable, Sendable, Equatable {
    public var days: [Int64]
    public var time: String

    public init(days: [Int64], time: String) {
        self.days = days
        self.time = time
    }
}

public struct ScheduleWeeks: Codable, Sendable, Equatable {
    public var weeks: Int64
    public var days: [Int64]
    public var time: String
    public var from: String

    public init(weeks: Int64, days: [Int64], time: String, from: String) {
        self.weeks = weeks
        self.days = days
        self.time = time
        self.from = from
    }
}

public struct ScheduleMonthly: Codable, Sendable, Equatable {
    public var day: Int64
    public var time: String

    public init(day: Int64, time: String) {
        self.day = day
        self.time = time
    }
}

public struct ScheduleInterval: Codable, Sendable, Equatable {
    public var minutes: UInt32
    public var days: [Int64]?
    public var from: String?
    public var to: String?

    public init(minutes: UInt32, days: [Int64]? = nil, from: String? = nil, to: String? = nil) {
        self.minutes = minutes
        self.days = days
        self.from = from
        self.to = to
    }
}

public struct ScheduleCron: Codable, Sendable, Equatable {
    public var expr: String

    public init(expr: String) {
        self.expr = expr
    }
}

public struct ScheduleOnce: Codable, Sendable, Equatable {
    public var at: String

    public init(at: String) {
        self.at = at
    }
}

public struct ScheduleManual: Codable, Sendable, Equatable {

    public init() {
    }
}

/// When a routine runs, read in the routine's time zone. Times are `HH:MM`; days are 0 (Sunday) to 6.
public enum Schedule: Codable, Sendable, Equatable {
    /// Every hour at this minute.
    case hourly(ScheduleHourly)
    case daily(ScheduleDaily)
    /// Monday to Friday.
    case weekdays(ScheduleWeekdays)
    case weekly(ScheduleWeekly)
    /// Every `weeks` weeks (2 to 4) on these days: the week that holds `from` (`2027-01-04`) runs, then every
    /// `weeks`th week after it and before it.
    case weeks(ScheduleWeeks)
    /// On this day of the month; a month without it is skipped.
    case monthly(ScheduleMonthly)
    /// Every this many minutes (5 at least) from the last run. With `days`, only on those weekdays (0 = Sunday); with
    /// `from` and `to` (`HH:MM`), only between those local times, both included. A run that would fall outside waits
    /// for the window to open.
    case interval(ScheduleInterval)
    /// A five-field cron expression (`0 9 * * 1-5`).
    case cron(ScheduleCron)
    /// Once, at this date and time (`2027-01-31T09:00`); it does not run again.
    case once(ScheduleOnce)
    /// Never on its own: only when started by hand, by its address or by what starts it (a mail, a message).
    case manual(ScheduleManual)
    /// A `type` this app does not know yet.
    case unknown(String)

    private enum TagKey: String, CodingKey { case tag = "type" }

    public init(from decoder: any Decoder) throws {
        let tag = try decoder.container(keyedBy: TagKey.self).decode(String.self, forKey: .tag)
        switch tag {
        case "hourly": self = .hourly(try ScheduleHourly(from: decoder))
        case "daily": self = .daily(try ScheduleDaily(from: decoder))
        case "weekdays": self = .weekdays(try ScheduleWeekdays(from: decoder))
        case "weekly": self = .weekly(try ScheduleWeekly(from: decoder))
        case "weeks": self = .weeks(try ScheduleWeeks(from: decoder))
        case "monthly": self = .monthly(try ScheduleMonthly(from: decoder))
        case "interval": self = .interval(try ScheduleInterval(from: decoder))
        case "cron": self = .cron(try ScheduleCron(from: decoder))
        case "once": self = .once(try ScheduleOnce(from: decoder))
        case "manual": self = .manual(try ScheduleManual(from: decoder))
        default: self = .unknown(tag)
        }
    }

    public func encode(to encoder: any Encoder) throws {
        var c = encoder.container(keyedBy: TagKey.self)
        switch self {
        case .hourly(let v): try c.encode("hourly", forKey: .tag); try v.encode(to: encoder)
        case .daily(let v): try c.encode("daily", forKey: .tag); try v.encode(to: encoder)
        case .weekdays(let v): try c.encode("weekdays", forKey: .tag); try v.encode(to: encoder)
        case .weekly(let v): try c.encode("weekly", forKey: .tag); try v.encode(to: encoder)
        case .weeks(let v): try c.encode("weeks", forKey: .tag); try v.encode(to: encoder)
        case .monthly(let v): try c.encode("monthly", forKey: .tag); try v.encode(to: encoder)
        case .interval(let v): try c.encode("interval", forKey: .tag); try v.encode(to: encoder)
        case .cron(let v): try c.encode("cron", forKey: .tag); try v.encode(to: encoder)
        case .once(let v): try c.encode("once", forKey: .tag); try v.encode(to: encoder)
        case .manual(let v): try c.encode("manual", forKey: .tag); try v.encode(to: encoder)
        case .unknown(let t): try c.encode(t, forKey: .tag)
        }
    }
}

/// One step of a routine after its own prompt. A route (`next`, `onError`, `onReject`) names a step's id, or for
/// `next` `end`; none goes on to the step after it. A route to the step itself or one before it goes back, at most
/// [`routine_parts::BACKS_MAX`] times a run.
public struct RoutineStep: Codable, Sendable, Equatable {
    public var id: String
    public var kind: StepKind
    /// An agent step's instruction.
    public var prompt: String?
    /// The bot an agent step asks; none is the routine's own.
    public var bot: String?
    /// A notify step's words.
    public var text: String?
    /// Whether a notify step adds what the step before gave.
    public var withBefore: Bool?
    public var when: StepWhen?
    /// Where the run goes after the step ends well.
    public var next: String?
    /// Where the run goes when an agent, fetch or extract step fails ("olmazsa"); none ends the run failed.
    public var onError: String?
    /// A fetch step's address: https, with `{{name}}` only after the host.
    public var url: String?
    /// An extract step's values, one `name=path` a line; the path's keys and list places are joined by dots.
    public var fields: String?
    /// How long a wait step waits.
    public var minutes: UInt32?
    /// What an approval step asks.
    public var question: String?
    /// How many days an approval step waits for an answer before the run stops.
    public var days: UInt32?
    /// Where the run goes when an approval is turned down; none stops the run.
    public var onReject: String?
    /// A command step's shell command, up to 4000 characters. `{{name}}` stands for the run's input of that name
    /// and is handed over as an environment variable, never pasted into the command.
    public var command: String?
    /// How many seconds a command step may run before it is killed, 1 to 600; none is 60.
    public var timeoutSeconds: UInt32?
    /// The model an agent step on the routine's own bot runs on; none is the routine's, else the bot's.
    public var model: String?
    /// What a wait step waits for besides time; none waits `minutes`. It waits `days` at most, then the run stops.
    public var on: WaitOn?
    /// Which events a wait step takes, as a trigger's filter reads (`{{name}}` standing for an input): a call's JSON
    /// fields, a mail's `from`, `to`, `subject` and `text`, a reply's `text`.
    public var filter: String?

    public init(id: String, kind: StepKind, prompt: String? = nil, bot: String? = nil, text: String? = nil, withBefore: Bool? = nil, when: StepWhen? = nil, next: String? = nil, onError: String? = nil, url: String? = nil, fields: String? = nil, minutes: UInt32? = nil, question: String? = nil, days: UInt32? = nil, onReject: String? = nil, command: String? = nil, timeoutSeconds: UInt32? = nil, model: String? = nil, on: WaitOn? = nil, filter: String? = nil) {
        self.id = id
        self.kind = kind
        self.prompt = prompt
        self.bot = bot
        self.text = text
        self.withBefore = withBefore
        self.when = when
        self.next = next
        self.onError = onError
        self.url = url
        self.fields = fields
        self.minutes = minutes
        self.question = question
        self.days = days
        self.onReject = onReject
        self.command = command
        self.timeoutSeconds = timeoutSeconds
        self.model = model
        self.on = on
        self.filter = filter
    }
}

/// What a step of a routine is.
public enum StepKind: Codable, Sendable, Equatable {
    case agent
    case notify
    case fetch
    case extract
    case wait
    case approval
    case command
    /// A value this app does not know yet.
    case unknown(String)

    public init(from decoder: any Decoder) throws {
        let s = try decoder.singleValueContainer().decode(String.self)
        switch s {
        case "agent": self = .agent
        case "notify": self = .notify
        case "fetch": self = .fetch
        case "extract": self = .extract
        case "wait": self = .wait
        case "approval": self = .approval
        case "command": self = .command
        default: self = .unknown(s)
        }
    }

    public func encode(to encoder: any Encoder) throws {
        var c = encoder.singleValueContainer()
        switch self {
        case .agent: try c.encode("agent")
        case .notify: try c.encode("notify")
        case .fetch: try c.encode("fetch")
        case .extract: try c.encode("extract")
        case .wait: try c.encode("wait")
        case .approval: try c.encode("approval")
        case .command: try c.encode("command")
        case .unknown(let s): try c.encode(s)
        }
    }
}

/// A step runs only when what reached it has (or, with `absent`, lacks) these words, passes `filter`, and when the
/// bot's model answers `ask` with yes. The words and the filter are looked at without a bot; any part may be left
/// empty, but not all.
public struct StepWhen: Codable, Sendable, Equatable {
    public var contains: String?
    /// A trigger's filter over the fields of the JSON that reached the step (`status=open`, `total>100`), `{{name}}`
    /// standing for an input.
    public var filter: String?
    /// The step `otherwise: goto` goes to.
    public var goto: String?
    /// A yes/no question a model judges on what reached the step (and on the words the run was given), up to 500
    /// characters. No means the step does not run.
    public var ask: String?
    public var absent: Bool?
    public var otherwise: Otherwise?

    public init(contains: String? = nil, filter: String? = nil, goto: String? = nil, ask: String? = nil, absent: Bool? = nil, otherwise: Otherwise? = nil) {
        self.contains = contains
        self.filter = filter
        self.goto = goto
        self.ask = ask
        self.absent = absent
        self.otherwise = otherwise
    }
}

/// What a step's condition does when it does not hold.
public enum Otherwise: Codable, Sendable, Equatable {
    case skip
    case end
    case goto
    /// A value this app does not know yet.
    case unknown(String)

    public init(from decoder: any Decoder) throws {
        let s = try decoder.singleValueContainer().decode(String.self)
        switch s {
        case "skip": self = .skip
        case "end": self = .end
        case "goto": self = .goto
        default: self = .unknown(s)
        }
    }

    public func encode(to encoder: any Encoder) throws {
        var c = encoder.singleValueContainer()
        switch self {
        case .skip: try c.encode("skip")
        case .end: try c.encode("end")
        case .goto: try c.encode("goto")
        case .unknown(let s): try c.encode(s)
        }
    }
}

/// What a wait step waits for, besides time.
public enum WaitOn: Codable, Sendable, Equatable {
    case webhook
    case mail
    case reply
    /// A value this app does not know yet.
    case unknown(String)

    public init(from decoder: any Decoder) throws {
        let s = try decoder.singleValueContainer().decode(String.self)
        switch s {
        case "webhook": self = .webhook
        case "mail": self = .mail
        case "reply": self = .reply
        default: self = .unknown(s)
        }
    }

    public func encode(to encoder: any Encoder) throws {
        var c = encoder.singleValueContainer()
        switch self {
        case .webhook: try c.encode("webhook")
        case .mail: try c.encode("mail")
        case .reply: try c.encode("reply")
        case .unknown(let s): try c.encode(s)
        }
    }
}

/// How a routine runs, besides what and when.
public struct RoutineSettings: Codable, Sendable, Equatable {
    /// The last day it runs on (`2026-12-31`), in its time zone; none runs on.
    public var endsOn: String?
    public var inputs: [RoutineInput]?
    public var missed: Missed?
    /// Each run is given what the last run that ended well reported, to say what changed.
    public var carryReport: Bool?
    /// It also runs once each time the server starts.
    public var onStartup: Bool?
    /// The model its runs use; none is the bot's.
    public var model: String?
    /// A page whose change is what a run at its time waits for: an unchanged page skips the run.
    public var watchUrl: String?
    /// A tool of one of the person's connections, called with no AI at each of its times like `watch_url` is read:
    /// a run goes only when its answer changed since the last. Only a tool that reads; not with `watch_url`.
    public var watchTool: WatchedTool?
    /// An address read with no AI before a run at its time: when it cannot be read, or its text lacks
    /// `check_holds`, the time is skipped and no AI is spent.
    public var checkUrl: String?
    /// Words the checked page must hold, without regard to case, for the run to go; none: only that it reads. When the
    /// page answers JSON and every line is a condition of a trigger's filter (`price<100`, `status=open`), they are
    /// read over its fields instead.
    public var checkHolds: String?
    /// A table of the person's read with no AI before a run at its time: unless a row of it passes the filter (any
    /// row, with none), the time is skipped and no AI is spent. With `check_url` too, both must let the run go.
    public var checkTable: TableTrigger?
    /// A file or folder in the bot's own folder, by its path there, checked with no AI before a run at its time: the
    /// time is skipped unless it is there and not empty (a folder with something in it).
    public var checkFile: String?
    /// What must have arrived since the routine's last run for a run at its time to go: `mail` (to its bot's
    /// address), `whatsapp` (a message to the person's linked account), either one; none: nothing is waited for.
    public var checkArrived: [String]?
    /// When the page or table checked first holds a time back, it is looked at again this many minutes later (5 to
    /// 180), for up to 12 hours after the time, before the next time comes; none: the time is skipped.
    public var checkAgainMinutes: UInt32?
    /// Its runs only look and report: every step of its bot that would change something is refused.
    public var reportOnly: Bool?
    /// A time when every AI account of its bot waits for its limit to reset is skipped, rather than run once one
    /// may answer again.
    public var skipAtLimit: Bool?
    /// The secret its webhook's sender signs calls with (GitHub, Stripe, Standard Webhooks or a plain HMAC-SHA256 of
    /// the body): a call whose signature does not hold is refused. None: the address alone lets a call in.
    public var hookSecret: String?
    /// Which webhook calls start a run, as a trigger's filter reads (`action=opened`, `amount>500`, one condition a line), over the
    /// fields of a JSON body by their dotted path (`pull_request.base.ref`), or `body` for a body of plain words. A
    /// call it turns away is answered and runs nothing. None: every call runs.
    public var hookFilter: String?
    /// A channel its answers also go to, of a chat app its bot is connected to; tried again for a while when the
    /// app does not take them.
    public var sendTo: ResultPlace?
    /// Where its runs write: always the bot's main chat, which a model of its own or looking only holds while a
    /// run goes on.
    public var runIn: RunPlace?
    /// It also runs for each new mail that passes the filter: in its owner's connected Gmail or Outlook inbox, or to
    /// the bot's own address.
    public var email: EmailTrigger?
    /// It also runs for each row the person adds or changes in one of their tables (a bot's own writes do not).
    public var table: TableTrigger?
    /// It also runs for each new top-level message in a channel of the person's paired Slack workspace.
    public var slack: SlackTrigger?
    /// It also runs for each new message in a Microsoft Teams channel the bot's Teams app reads.
    public var teams: TeamsTrigger?
    /// It also runs for each new message in a Telegram group its bot's Telegram bot is in.
    public var telegram: TelegramTrigger?
    /// It also runs shortly before or after an event of the person's primary Google Calendar.
    public var calendar: CalendarTrigger?
    /// It also runs when a chat one of the person's WhatsApp links reads goes quiet after new messages.
    public var whatsapp: WhatsAppTrigger?
    /// A call to its web address is posted in its chat as its bot's message, as it came, with no AI and no run of
    /// the prompt: for a sender whose words are the message (an alert, a form).
    public var hookPost: Bool?
    /// A call to its web address that repeats an alert is held back rather than run: one whose alert a run still goes
    /// on or a call waits in line with, and one whose alert woke the routine three times in a day.
    public var holdRepeats: Bool?
    /// More checks made with no AI before a run at its time, all of which must hold (at most
    /// [`routine_parts::CHECKS_MAX`]); with the `check_*` fields, those must hold too.
    public var checks: [RoutineCheck]?
    /// Written in its chat with no AI when a time is skipped because a check held it back, after the last look; none
    /// says nothing.
    public var otherwise: String?
    /// Before a run that something from outside started (a call, a mail, a message, a watched page), a small model
    /// is asked whether it brings anything new to do; when it says no, the run is skipped with its reason.
    public var gate: Bool?

    public init(endsOn: String? = nil, inputs: [RoutineInput]? = nil, missed: Missed? = nil, carryReport: Bool? = nil, onStartup: Bool? = nil, model: String? = nil, watchUrl: String? = nil, watchTool: WatchedTool? = nil, checkUrl: String? = nil, checkHolds: String? = nil, checkTable: TableTrigger? = nil, checkFile: String? = nil, checkArrived: [String]? = nil, checkAgainMinutes: UInt32? = nil, reportOnly: Bool? = nil, skipAtLimit: Bool? = nil, hookSecret: String? = nil, hookFilter: String? = nil, sendTo: ResultPlace? = nil, runIn: RunPlace? = nil, email: EmailTrigger? = nil, table: TableTrigger? = nil, slack: SlackTrigger? = nil, teams: TeamsTrigger? = nil, telegram: TelegramTrigger? = nil, calendar: CalendarTrigger? = nil, whatsapp: WhatsAppTrigger? = nil, hookPost: Bool? = nil, holdRepeats: Bool? = nil, checks: [RoutineCheck]? = nil, otherwise: String? = nil, gate: Bool? = nil) {
        self.endsOn = endsOn
        self.inputs = inputs
        self.missed = missed
        self.carryReport = carryReport
        self.onStartup = onStartup
        self.model = model
        self.watchUrl = watchUrl
        self.watchTool = watchTool
        self.checkUrl = checkUrl
        self.checkHolds = checkHolds
        self.checkTable = checkTable
        self.checkFile = checkFile
        self.checkArrived = checkArrived
        self.checkAgainMinutes = checkAgainMinutes
        self.reportOnly = reportOnly
        self.skipAtLimit = skipAtLimit
        self.hookSecret = hookSecret
        self.hookFilter = hookFilter
        self.sendTo = sendTo
        self.runIn = runIn
        self.email = email
        self.table = table
        self.slack = slack
        self.teams = teams
        self.telegram = telegram
        self.calendar = calendar
        self.whatsapp = whatsapp
        self.hookPost = hookPost
        self.holdRepeats = holdRepeats
        self.checks = checks
        self.otherwise = otherwise
        self.gate = gate
    }
}

/// A value the routine's prompt and steps name as `{{name}}`; a run started by hand may give another.
public struct RoutineInput: Codable, Sendable, Equatable {
    public var name: String
    public var value: String?

    public init(name: String, value: String? = nil) {
        self.name = name
        self.value = value
    }
}

/// What a routine does when its time came while the server was off.
public enum Missed: Codable, Sendable, Equatable {
    case run
    case skip
    /// A value this app does not know yet.
    case unknown(String)

    public init(from decoder: any Decoder) throws {
        let s = try decoder.singleValueContainer().decode(String.self)
        switch s {
        case "run": self = .run
        case "skip": self = .skip
        default: self = .unknown(s)
        }
    }

    public func encode(to encoder: any Encoder) throws {
        var c = encoder.singleValueContainer()
        switch self {
        case .run: try c.encode("run")
        case .skip: try c.encode("skip")
        case .unknown(let s): try c.encode(s)
        }
    }
}

/// A connection's tool whose answer a routine watches (`RoutineSettings.watch_tool`).
public struct WatchedTool: Codable, Sendable, Equatable {
    /// The connection's name as the bots know it (its slug).
    public var connection: String
    public var tool: String
    /// What it is called with: a JSON object as text, or empty for none.
    public var arguments: String?

    public init(connection: String, tool: String, arguments: String? = nil) {
        self.connection = connection
        self.tool = tool
        self.arguments = arguments
    }
}

/// A table row as the trigger: the filter's fields are the table's column names.
public struct TableTrigger: Codable, Sendable, Equatable {
    /// The table's id.
    public var table: String
    public var filter: String?

    public init(table: String, filter: String? = nil) {
        self.table = table
        self.filter = filter
    }
}

/// A channel of a chat app a routine's answers go to.
public struct ResultPlace: Codable, Sendable, Equatable {
    /// `slack`, `discord` or `teams`.
    public var app: String
    /// The channel's id there (Slack `C0123…`, a Discord channel's number, a Teams conversation id).
    public var channel: String

    public init(app: String, channel: String) {
        self.app = app
        self.channel = channel
    }
}

/// Where a routine's runs write. Every run writes in the bot's main chat with the person, where they read it with the
/// rest; `own` and `each` (the routine's own chat, a new chat for each run) are what older apps may still send, and
/// the server takes them as `chat`.
public enum RunPlace: Codable, Sendable, Equatable {
    case chat
    case own
    case each
    /// A value this app does not know yet.
    case unknown(String)

    public init(from decoder: any Decoder) throws {
        let s = try decoder.singleValueContainer().decode(String.self)
        switch s {
        case "chat": self = .chat
        case "own": self = .own
        case "each": self = .each
        default: self = .unknown(s)
        }
    }

    public func encode(to encoder: any Encoder) throws {
        var c = encoder.singleValueContainer()
        switch self {
        case .chat: try c.encode("chat")
        case .own: try c.encode("own")
        case .each: try c.encode("each")
        case .unknown(let s): try c.encode(s)
        }
    }
}

/// A filter is one condition a line, all of which must hold: `field=value` (the same, without regard to case),
/// `field!=value`, `field~=text` (holds the text) or `field` alone (is not empty). Empty means always.
/// Mail's fields are `from`, `to`, `subject` and `text`.
public struct EmailTrigger: Codable, Sendable, Equatable {
    public var filter: String?
    /// Mail to the bot's own address, not to the person's Gmail inbox: no Gmail connection is needed, and a mail
    /// starts its run as it arrives.
    public var own: Bool?
    /// Mail in the inbox of the person's connected Outlook, not of their Gmail. Means nothing with `own`.
    public var outlook: Bool?

    public init(filter: String? = nil, own: Bool? = nil, outlook: Bool? = nil) {
        self.filter = filter
        self.own = own
        self.outlook = outlook
    }
}

/// A Slack message as the trigger. The filter's fields are `from`, `text` and, for a reaction, `emoji` (its name,
/// such as `white_check_mark`).
public struct SlackTrigger: Codable, Sendable, Equatable {
    /// The channel's id: `C…` for a channel, `G…` for a private one.
    public var channel: String
    public var filter: String?
    /// It also runs when someone adds a reaction to a message of the channel; `from` is who reacted and `text` the
    /// message. The Slack app needs the `reaction_added` event and the `reactions:read` permission.
    public var reactions: Bool?

    public init(channel: String, filter: String? = nil, reactions: Bool? = nil) {
        self.channel = channel
        self.filter = filter
        self.reactions = reactions
    }
}

/// A Teams channel's message as the trigger. The filter's fields are `from` and `text`. Teams gives an app only the
/// messages that mention it, unless its manifest asks for a team's channel messages (`ChannelMessage.Read.Group`).
public struct TeamsTrigger: Codable, Sendable, Equatable {
    /// The channel's conversation id, as Teams gives it (`19:…@thread.tacv2`); a reply in one of its threads counts.
    public var channel: String
    public var filter: String?

    public init(channel: String, filter: String? = nil) {
        self.channel = channel
        self.filter = filter
    }
}

/// A Telegram group's message as the trigger, read by the Telegram bot the routine's own bot is connected to. The
/// filter's fields are `from` (the sender's name, `@username` or number), `chat` (the group's title) and `text`.
/// Telegram gives a bot only the messages that speak to it, unless its privacy mode is off or it is an admin there.
public struct TelegramTrigger: Codable, Sendable, Equatable {
    /// The group: its number (`-100…`), or a public group's `@username`. Always named, since anyone may add a
    /// Telegram bot to a group of theirs, and its messages would then start runs.
    public var chat: String
    public var filter: String?

    public init(chat: String, filter: String? = nil) {
        self.chat = chat
        self.filter = filter
    }
}

/// A calendar event as the trigger. The filter's fields are `title`, `guest`, `organizer` and `description`.
public struct CalendarTrigger: Codable, Sendable, Equatable {
    public var when: CalendarWhen?
    /// How many minutes before the start or after the end, 0 to 1440.
    public var minutes: UInt32?
    public var filter: String?

    public init(when: CalendarWhen? = nil, minutes: UInt32? = nil, filter: String? = nil) {
        self.when = when
        self.minutes = minutes
        self.filter = filter
    }
}

/// Whether a calendar trigger runs before an event starts or after it ends.
public enum CalendarWhen: Codable, Sendable, Equatable {
    case before
    case after
    /// A value this app does not know yet.
    case unknown(String)

    public init(from decoder: any Decoder) throws {
        let s = try decoder.singleValueContainer().decode(String.self)
        switch s {
        case "before": self = .before
        case "after": self = .after
        default: self = .unknown(s)
        }
    }

    public func encode(to encoder: any Encoder) throws {
        var c = encoder.singleValueContainer()
        switch self {
        case .before: try c.encode("before")
        case .after: try c.encode("after")
        case .unknown(let s): try c.encode(s)
        }
    }
}

/// New WhatsApp messages as the trigger: a run starts once a chat the link reads has been quiet for `wait` seconds
/// after them (at once with none), and is given the messages that came since its last run for that chat. The filter's
/// fields are `from` (the sender's number or name), `chat` (the chat's number, address or name) and `text`.
public struct WhatsAppTrigger: Codable, Sendable, Equatable {
    /// The link's id.
    public var link: String
    /// One chat (a number, or a group's address ending `@g.us`); none for every direct chat the link reads. A group
    /// starts a run only when it is named here.
    public var chat: String?
    public var filter: String?
    /// The run may answer the direct chat that started it without the person pressing Send, at most a few messages an
    /// hour; anything else it writes waits as a draft. Never a group.
    public var answer: Bool?
    /// How long a chat stays quiet before its new messages start a run, in seconds, at most
    /// [`WHATSAPP_WAIT_MAX`]. People write in bursts, so waiting gives one run the whole of what was said; 0 starts a run
    /// for each message as it comes, the next ones following once the run before is done.
    public var wait: UInt32?

    public init(link: String, chat: String? = nil, filter: String? = nil, answer: Bool? = nil, wait: UInt32? = nil) {
        self.link = link
        self.chat = chat
        self.filter = filter
        self.answer = answer
        self.wait = wait
    }
}

/// A check made with no AI before a run at its time. With `absent` it holds when what it looks for is not there
/// (not for a number). With `ask`, a small model also answers this yes/no question on what it found.
public struct RoutineCheck: Codable, Sendable, Equatable {
    public var kind: CheckKind
    public var absent: Bool?
    /// A page's or a number's address (https).
    public var url: String?
    /// A tool's, or a number's when it reads one from a tool.
    public var tool: WatchedTool?
    /// A table's id.
    public var table: String?
    /// A trigger's filter over what it found: a table's columns, a mail's `from`, `to`, `subject` and `text`, a
    /// message's `from`, `chat` and `text`, a JSON answer's fields.
    public var filter: String?
    /// Words what it found must hold, without regard to case.
    public var contains: String?
    /// A file's path in the bot's folder, or a pattern over the paths in it.
    public var path: String?
    /// How many files must match a file check's path, 1 to 1000; none is one.
    public var min: UInt32?
    /// How far back a mail or message counts, in hours (1 to 720); none: since the routine's last run. For a file,
    /// how recently it changed; none: at any time.
    public var hours: UInt32?
    public var number: NumberRule?
    /// A command check's shell command.
    public var command: String?
    /// A yes/no question a small model answers on what the check found, up to 500 characters.
    public var ask: String?

    public init(kind: CheckKind, absent: Bool? = nil, url: String? = nil, tool: WatchedTool? = nil, table: String? = nil, filter: String? = nil, contains: String? = nil, path: String? = nil, min: UInt32? = nil, hours: UInt32? = nil, number: NumberRule? = nil, command: String? = nil, ask: String? = nil) {
        self.kind = kind
        self.absent = absent
        self.url = url
        self.tool = tool
        self.table = table
        self.filter = filter
        self.contains = contains
        self.path = path
        self.min = min
        self.hours = hours
        self.number = number
        self.command = command
        self.ask = ask
    }
}

/// What a check before a run looks at.
public enum CheckKind: Codable, Sendable, Equatable {
    case page
    case tool
    case table
    case file
    case mail
    case whatsapp
    case number
    case command
    /// A value this app does not know yet.
    case unknown(String)

    public init(from decoder: any Decoder) throws {
        let s = try decoder.singleValueContainer().decode(String.self)
        switch s {
        case "page": self = .page
        case "tool": self = .tool
        case "table": self = .table
        case "file": self = .file
        case "mail": self = .mail
        case "whatsapp": self = .whatsapp
        case "number": self = .number
        case "command": self = .command
        default: self = .unknown(s)
        }
    }

    public func encode(to encoder: any Encoder) throws {
        var c = encoder.singleValueContainer()
        switch self {
        case .page: try c.encode("page")
        case .tool: try c.encode("tool")
        case .table: try c.encode("table")
        case .file: try c.encode("file")
        case .mail: try c.encode("mail")
        case .whatsapp: try c.encode("whatsapp")
        case .number: try c.encode("number")
        case .command: try c.encode("command")
        case .unknown(let s): try c.encode(s)
        }
    }
}

/// How a check reads a number and when it holds. The number is found at `path` in a JSON answer (`data.price`), or
/// after the words `after`, or else it is the first number in the text; `1.234,5` and `1,234.5` both read.
public struct NumberRule: Codable, Sendable, Equatable {
    public var path: String?
    public var after: String?
    /// It holds when the number is above this.
    public var above: Double?
    /// It holds when the number is below this.
    public var below: Double?
    /// It holds when the number is more than this many percent away from the average of the last `readings`
    /// readings at the routine's times (either way).
    public var away: Double?
    /// How many readings the average is over, [`READINGS_MIN`] to [`READINGS_MAX`]; none is 10.
    public var readings: UInt32?

    public init(path: String? = nil, after: String? = nil, above: Double? = nil, below: Double? = nil, away: Double? = nil, readings: UInt32? = nil) {
        self.path = path
        self.after = after
        self.above = above
        self.below = below
        self.away = away
        self.readings = readings
    }
}

/// A spot on a routine's flow view, in points from its top left.
public struct FlowPoint: Codable, Sendable, Equatable {
    public var x: Int32
    public var y: Int32

    public init(x: Int32, y: Int32) {
        self.x = x
        self.y = y
    }
}

/// A note on a routine's flow view, to say what the routine is for or how its parts fit.
public struct FlowNote: Codable, Sendable, Equatable {
    public var id: String
    public var x: Int32
    public var y: Int32
    public var w: Int32
    public var h: Int32
    public var text: String?
    public var color: NoteColor?

    public init(id: String, x: Int32, y: Int32, w: Int32, h: Int32, text: String? = nil, color: NoteColor? = nil) {
        self.id = id
        self.x = x
        self.y = y
        self.w = w
        self.h = h
        self.text = text
        self.color = color
    }
}

public enum NoteColor: Codable, Sendable, Equatable {
    case yellow
    case orange
    case pink
    case blue
    case green
    case purple
    /// A value this app does not know yet.
    case unknown(String)

    public init(from decoder: any Decoder) throws {
        let s = try decoder.singleValueContainer().decode(String.self)
        switch s {
        case "yellow": self = .yellow
        case "orange": self = .orange
        case "pink": self = .pink
        case "blue": self = .blue
        case "green": self = .green
        case "purple": self = .purple
        default: self = .unknown(s)
        }
    }

    public func encode(to encoder: any Encoder) throws {
        var c = encoder.singleValueContainer()
        switch self {
        case .yellow: try c.encode("yellow")
        case .orange: try c.encode("orange")
        case .pink: try c.encode("pink")
        case .blue: try c.encode("blue")
        case .green: try c.encode("green")
        case .purple: try c.encode("purple")
        case .unknown(let s): try c.encode(s)
        }
    }
}

/// A card a bot shows in a chat during a turn: questions or a form it waits on, or a status it keeps up to date.
/// Only the agent's own words are in it; the apps write the fixed labels (Send, Skip) in their language.
public struct Card: Codable, Sendable, Equatable {
    public var id: String
    public var chat: String
    public var turn: String
    public var bot: String
    public var spec: CardSpec
    public var state: CardState
    /// What the person gave, once answered. A secret answer is never here.
    public var answer: CardAnswer?
    /// Unix milliseconds.
    public var createdAt: Int64
    public var answeredAt: Int64?
    /// The bot's reviewer's line on an approval card: something the person may want to look at before answering.
    public var review: String?
    /// The chat the card shows and waits in when not `chat`: a bot asked it while answering another bot, in a chat the
    /// person does not read, so it shows where the asking bot wrote from. Words written there answer it.
    public var shownIn: String?
    /// The server asked it itself, before it acts for the chat's owner (a change of a bot, a mail, a saved password):
    /// in a chat others read too, only the owner answers it.
    public var byServer: Bool?

    public init(id: String, chat: String, turn: String, bot: String, spec: CardSpec, state: CardState, answer: CardAnswer? = nil, createdAt: Int64, answeredAt: Int64? = nil, review: String? = nil, shownIn: String? = nil, byServer: Bool? = nil) {
        self.id = id
        self.chat = chat
        self.turn = turn
        self.bot = bot
        self.spec = spec
        self.state = state
        self.answer = answer
        self.createdAt = createdAt
        self.answeredAt = answeredAt
        self.review = review
        self.shownIn = shownIn
        self.byServer = byServer
    }
}

public struct CardSpecQuestion: Codable, Sendable, Equatable {
    public var questions: [CardQuestion]

    public init(questions: [CardQuestion]) {
        self.questions = questions
    }
}

public struct CardSpecForm: Codable, Sendable, Equatable {
    public var title: String
    public var fields: [FormField]
    /// The send button's label; the app's own when none.
    public var submit: String?
    /// A line adding up number fields as they are filled in.
    public var total: FormTotal?

    public init(title: String, fields: [FormField], submit: String? = nil, total: FormTotal? = nil) {
        self.title = title
        self.fields = fields
        self.submit = submit
        self.total = total
    }
}

public struct CardSpecStatus: Codable, Sendable, Equatable {
    public var title: String
    public var text: String?
    public var progress: StatusProgress

    public init(title: String, text: String? = nil, progress: StatusProgress) {
        self.title = title
        self.text = text
        self.progress = progress
    }
}

public struct CardSpecPage: Codable, Sendable, Equatable {
    public var title: String
    /// The app it is ([`PageApp::id`]), saved among the person's apps or not yet.
    public var app: String
    /// Where the page opens, a path on the server ([`PageApp::link`]).
    public var link: String

    public init(title: String, app: String, link: String) {
        self.title = title
        self.app = app
        self.link = link
    }
}

public struct CardSpecStats: Codable, Sendable, Equatable {
    public var title: String?
    public var stats: [CardStat]

    public init(title: String? = nil, stats: [CardStat]) {
        self.title = title
        self.stats = stats
    }
}

public struct CardSpecChart: Codable, Sendable, Equatable {
    public var title: String
    public var chart: ChartKind?
    /// What runs along the bottom, in order.
    public var labels: [String]
    public var series: [ChartSeries]
    /// What the values count (`TL`, `kWh`, `%`), written after them.
    public var unit: String?

    public init(title: String, chart: ChartKind? = nil, labels: [String], series: [ChartSeries], unit: String? = nil) {
        self.title = title
        self.chart = chart
        self.labels = labels
        self.series = series
        self.unit = unit
    }
}

public struct CardSpecTimeline: Codable, Sendable, Equatable {
    public var title: String
    /// The day, `YYYY-MM-DD`, when it is not today.
    public var day: String?
    /// In the order they start.
    public var events: [TimelineEvent]

    public init(title: String, day: String? = nil, events: [TimelineEvent]) {
        self.title = title
        self.day = day
        self.events = events
    }
}

public struct CardSpecItems: Codable, Sendable, Equatable {
    public var title: String?
    public var layout: ItemsLayout?
    public var items: [CardItem]
    public var total: ItemsTotal?
    /// Up to two buttons for the whole card, such as `Buy all`; a press sends [`items::card_action_words`].
    public var actions: [String]?

    public init(title: String? = nil, layout: ItemsLayout? = nil, items: [CardItem], total: ItemsTotal? = nil, actions: [String]? = nil) {
        self.title = title
        self.layout = layout
        self.items = items
        self.total = total
        self.actions = actions
    }
}

public struct CardSpecConnect: Codable, Sendable, Equatable {
    public var service: String
    public var name: String
    public var why: String
    public var connected: Bool?

    public init(service: String, name: String, why: String, connected: Bool? = nil) {
        self.service = service
        self.name = name
        self.why = why
        self.connected = connected
    }
}

public enum CardSpec: Codable, Sendable, Equatable {
    /// One to three questions; each is answered by choosing among its options or, without options, in words.
    case question(CardSpecQuestion)
    case form(CardSpecForm)
    /// What the bot is doing; nothing to answer.
    case status(CardSpecStatus)
    /// A page the bot made (an HTML file in its folder), to open in a browser and keep among the person's apps.
    /// Nothing to answer.
    case page(CardSpecPage)
    /// Headline numbers side by side, each with what it counts and how it moved. Nothing to answer.
    case stats(CardSpecStats)
    /// Bars or lines over a few labels: one value per label in each series. Nothing to answer.
    case chart(CardSpecChart)
    /// A day's events on its hours. Nothing to answer.
    case timeline(CardSpecTimeline)
    /// Things to choose among: products, places, payments, options side by side ([`items`]). Nothing to answer; a
    /// press on a choice or a button sends the person's message.
    case items(CardSpecItems)
    /// A service the bot needs and the person has not connected: the catalog entry's id ([`CatalogConnection::id`])
    /// and name, and what the bot needs it for in its words. Its button opens the service's page in the app. Nothing to
    /// answer; once the person connects it and the bot may use it, the bot is woken to go on and `connected` is set.
    case connect(CardSpecConnect)
    /// A `kind` this app does not know yet.
    case unknown(String)

    private enum TagKey: String, CodingKey { case tag = "kind" }

    public init(from decoder: any Decoder) throws {
        let tag = try decoder.container(keyedBy: TagKey.self).decode(String.self, forKey: .tag)
        switch tag {
        case "question": self = .question(try CardSpecQuestion(from: decoder))
        case "form": self = .form(try CardSpecForm(from: decoder))
        case "status": self = .status(try CardSpecStatus(from: decoder))
        case "page": self = .page(try CardSpecPage(from: decoder))
        case "stats": self = .stats(try CardSpecStats(from: decoder))
        case "chart": self = .chart(try CardSpecChart(from: decoder))
        case "timeline": self = .timeline(try CardSpecTimeline(from: decoder))
        case "items": self = .items(try CardSpecItems(from: decoder))
        case "connect": self = .connect(try CardSpecConnect(from: decoder))
        default: self = .unknown(tag)
        }
    }

    public func encode(to encoder: any Encoder) throws {
        var c = encoder.container(keyedBy: TagKey.self)
        switch self {
        case .question(let v): try c.encode("question", forKey: .tag); try v.encode(to: encoder)
        case .form(let v): try c.encode("form", forKey: .tag); try v.encode(to: encoder)
        case .status(let v): try c.encode("status", forKey: .tag); try v.encode(to: encoder)
        case .page(let v): try c.encode("page", forKey: .tag); try v.encode(to: encoder)
        case .stats(let v): try c.encode("stats", forKey: .tag); try v.encode(to: encoder)
        case .chart(let v): try c.encode("chart", forKey: .tag); try v.encode(to: encoder)
        case .timeline(let v): try c.encode("timeline", forKey: .tag); try v.encode(to: encoder)
        case .items(let v): try c.encode("items", forKey: .tag); try v.encode(to: encoder)
        case .connect(let v): try c.encode("connect", forKey: .tag); try v.encode(to: encoder)
        case .unknown(let t): try c.encode(t, forKey: .tag)
        }
    }
}

public struct CardQuestion: Codable, Sendable, Equatable {
    public var id: String
    public var question: String
    public var detail: String?
    /// None: answered in words.
    public var options: [CardOption]?
    /// More than one option may be chosen.
    public var multiple: Bool?
    /// The answer is shown masked and kept only by the bot (a one-time code). The app asks it in place of the
    /// message field.
    public var secret: Bool?

    public init(id: String, question: String, detail: String? = nil, options: [CardOption]? = nil, multiple: Bool? = nil, secret: Bool? = nil) {
        self.id = id
        self.question = question
        self.detail = detail
        self.options = options
        self.multiple = multiple
        self.secret = secret
    }
}

public struct CardOption: Codable, Sendable, Equatable {
    public var id: String
    public var label: String
    public var description: String?

    public init(id: String, label: String, description: String? = nil) {
        self.id = id
        self.label = label
        self.description = description
    }
}

public struct FormField: Codable, Sendable, Equatable {
    public var id: String
    public var kind: FieldKind
    public var label: String
    public var required: Bool?
    public var placeholder: String?
    /// The choices of a `select`.
    public var options: [String]?
    /// Filled in when the form shows.
    public var value: String?
    /// A password: written masked, never shown back, and kept by the server only. Only forms the server asks
    /// itself have one (a site's sign-in); an app that does not know it shows a plain field.
    public var secret: Bool?
    /// A counter's bounds.
    public var min: Int64?
    public var max: Int64?

    public init(id: String, kind: FieldKind, label: String, required: Bool? = nil, placeholder: String? = nil, options: [String]? = nil, value: String? = nil, secret: Bool? = nil, min: Int64? = nil, max: Int64? = nil) {
        self.id = id
        self.kind = kind
        self.label = label
        self.required = required
        self.placeholder = placeholder
        self.options = options
        self.value = value
        self.secret = secret
        self.min = min
        self.max = max
    }
}

public enum FieldKind: Codable, Sendable, Equatable {
    case text
    case textarea
    case select
    case date
    case number
    case checkbox
    case counter
    /// A value this app does not know yet.
    case unknown(String)

    public init(from decoder: any Decoder) throws {
        let s = try decoder.singleValueContainer().decode(String.self)
        switch s {
        case "text": self = .text
        case "textarea": self = .textarea
        case "select": self = .select
        case "date": self = .date
        case "number": self = .number
        case "checkbox": self = .checkbox
        case "counter": self = .counter
        default: self = .unknown(s)
        }
    }

    public func encode(to encoder: any Encoder) throws {
        var c = encoder.singleValueContainer()
        switch self {
        case .text: try c.encode("text")
        case .textarea: try c.encode("textarea")
        case .select: try c.encode("select")
        case .date: try c.encode("date")
        case .number: try c.encode("number")
        case .checkbox: try c.encode("checkbox")
        case .counter: try c.encode("counter")
        case .unknown(let s): try c.encode(s)
        }
    }
}

/// A form's line that adds up its number fields as they are filled in.
public struct FormTotal: Codable, Sendable, Equatable {
    public var label: String
    /// The ids of the number fields it adds.
    public var of: [String]

    public init(label: String, of: [String]) {
        self.label = label
        self.of = of
    }
}

public enum StatusProgress: Codable, Sendable, Equatable {
    case working
    case done
    case failed
    /// A value this app does not know yet.
    case unknown(String)

    public init(from decoder: any Decoder) throws {
        let s = try decoder.singleValueContainer().decode(String.self)
        switch s {
        case "working": self = .working
        case "done": self = .done
        case "failed": self = .failed
        default: self = .unknown(s)
        }
    }

    public func encode(to encoder: any Encoder) throws {
        var c = encoder.singleValueContainer()
        switch self {
        case .working: try c.encode("working")
        case .done: try c.encode("done")
        case .failed: try c.encode("failed")
        case .unknown(let s): try c.encode(s)
        }
    }
}

public struct CardStat: Codable, Sendable, Equatable {
    public var label: String
    /// As it is shown: `1.284`, `₺12.500`, `%94`.
    public var value: String
    /// How it moved, as it is shown: `+12%`, `-3`.
    public var delta: String?
    public var trend: Trend?
    /// A line under it: the period, the source.
    public var caption: String?

    public init(label: String, value: String, delta: String? = nil, trend: Trend? = nil, caption: String? = nil) {
        self.label = label
        self.value = value
        self.delta = delta
        self.trend = trend
        self.caption = caption
    }
}

/// Which way a number moved; up is not always good, so the app colours only the arrow.
public enum Trend: Codable, Sendable, Equatable {
    case up
    case down
    case flat
    /// A value this app does not know yet.
    case unknown(String)

    public init(from decoder: any Decoder) throws {
        let s = try decoder.singleValueContainer().decode(String.self)
        switch s {
        case "up": self = .up
        case "down": self = .down
        case "flat": self = .flat
        default: self = .unknown(s)
        }
    }

    public func encode(to encoder: any Encoder) throws {
        var c = encoder.singleValueContainer()
        switch self {
        case .up: try c.encode("up")
        case .down: try c.encode("down")
        case .flat: try c.encode("flat")
        case .unknown(let s): try c.encode(s)
        }
    }
}

public enum ChartKind: Codable, Sendable, Equatable {
    case bar
    case line
    case donut
    /// A value this app does not know yet.
    case unknown(String)

    public init(from decoder: any Decoder) throws {
        let s = try decoder.singleValueContainer().decode(String.self)
        switch s {
        case "bar": self = .bar
        case "line": self = .line
        case "donut": self = .donut
        default: self = .unknown(s)
        }
    }

    public func encode(to encoder: any Encoder) throws {
        var c = encoder.singleValueContainer()
        switch self {
        case .bar: try c.encode("bar")
        case .line: try c.encode("line")
        case .donut: try c.encode("donut")
        case .unknown(let s): try c.encode(s)
        }
    }
}

public struct ChartSeries: Codable, Sendable, Equatable {
    public var label: String
    /// One for each label; none where there is no value.
    public var values: [Double?]
    /// One of the chart colours (`blue`, `orange`, `aqua`, `yellow`, `magenta`, `green`, `violet`, `red`), given by
    /// the server so every app paints a chart alike.
    public var color: String
    /// A donut's slices: one chart colour for each label, given by the server.
    public var colors: [String]?

    public init(label: String, values: [Double?], color: String, colors: [String]? = nil) {
        self.label = label
        self.values = values
        self.color = color
        self.colors = colors
    }
}

public struct TimelineEvent: Codable, Sendable, Equatable {
    public var label: String
    /// `HH:MM`.
    public var start: String
    /// `HH:MM`, after `start`; none for a moment.
    public var end: String?
    public var detail: String?
    /// One of the chart colours, as for [`ChartSeries::color`].
    public var color: String

    public init(label: String, start: String, end: String? = nil, detail: String? = nil, color: String) {
        self.label = label
        self.start = start
        self.end = end
        self.detail = detail
        self.color = color
    }
}

/// How the things are laid out.
public enum ItemsLayout: Codable, Sendable, Equatable {
    case cards
    case list
    /// A value this app does not know yet.
    case unknown(String)

    public init(from decoder: any Decoder) throws {
        let s = try decoder.singleValueContainer().decode(String.self)
        switch s {
        case "cards": self = .cards
        case "list": self = .list
        default: self = .unknown(s)
        }
    }

    public func encode(to encoder: any Encoder) throws {
        var c = encoder.singleValueContainer()
        switch self {
        case .cards: try c.encode("cards")
        case .list: try c.encode("list")
        case .unknown(let s): try c.encode(s)
        }
    }
}

/// One thing on an items card.
public struct CardItem: Codable, Sendable, Equatable {
    public var title: String
    /// A line under the title: the kind of thing, the place, the seller.
    public var subtitle: String?
    /// A few short lines more: a date and a card, opening hours, what it is good for.
    public var lines: [String]?
    /// The price as it is shown (`$49`, `₺1.250`).
    public var price: String?
    /// The price before, drawn struck through.
    public var was: String?
    /// A short tag over it: `Deal`, `My pick`.
    public var badge: String?
    /// Out of 5.
    public var rating: Double?
    /// A picture: the path of a file in the bot's folders, as it wrote it; the app fetches it as it does a file a
    /// reply names (`GET /api/chats/{chat}/file`).
    public var image: String?
    /// An `https` address the person opens in their browser.
    public var link: String?
    /// Short choices to press, such as the times a table is free; a press sends [`CardItem::choice_words`].
    public var choices: [String]?
    /// Up to two buttons, such as `Reserve` or `Add to list`; a press sends [`CardItem::action_words`].
    public var actions: [String]?

    public init(title: String, subtitle: String? = nil, lines: [String]? = nil, price: String? = nil, was: String? = nil, badge: String? = nil, rating: Double? = nil, image: String? = nil, link: String? = nil, choices: [String]? = nil, actions: [String]? = nil) {
        self.title = title
        self.subtitle = subtitle
        self.lines = lines
        self.price = price
        self.was = was
        self.badge = badge
        self.rating = rating
        self.image = image
        self.link = link
        self.choices = choices
        self.actions = actions
    }
}

/// The line under an items card: what the things come to together.
public struct ItemsTotal: Codable, Sendable, Equatable {
    public var label: String
    /// As it is shown.
    public var value: String
    /// A line under it: the savings, what is left out.
    public var note: String?

    public init(label: String, value: String, note: String? = nil) {
        self.label = label
        self.value = value
        self.note = note
    }
}

public enum CardState: Codable, Sendable, Equatable {
    case answered
    case pending
    case skipped
    case expired
    case shown
    /// A value this app does not know yet.
    case unknown(String)

    public init(from decoder: any Decoder) throws {
        let s = try decoder.singleValueContainer().decode(String.self)
        switch s {
        case "answered": self = .answered
        case "pending": self = .pending
        case "skipped": self = .skipped
        case "expired": self = .expired
        case "shown": self = .shown
        default: self = .unknown(s)
        }
    }

    public func encode(to encoder: any Encoder) throws {
        var c = encoder.singleValueContainer()
        switch self {
        case .answered: try c.encode("answered")
        case .pending: try c.encode("pending")
        case .skipped: try c.encode("skipped")
        case .expired: try c.encode("expired")
        case .shown: try c.encode("shown")
        case .unknown(let s): try c.encode(s)
        }
    }
}

/// What the person gave: the values of each question or field, or words written in the chat instead.
public struct CardAnswer: Codable, Sendable, Equatable {
    public var values: [CardValue]?
    /// Written in the chat while the card waited.
    public var text: String?

    public init(values: [CardValue]? = nil, text: String? = nil) {
        self.values = values
        self.text = text
    }
}

/// The answer to one question or field: the ids of the chosen options, or the one text written.
public struct CardValue: Codable, Sendable, Equatable {
    public var id: String
    public var values: [String]

    public init(id: String, values: [String]) {
        self.id = id
        self.values = values
    }
}

/// Where one person keeps a bot in their sidebar: pinned among the large faces at the top or not, and its order
/// there or in its section. It is that person's alone; the bot's group is its owner's and is on the bot.
public struct BotPlace: Codable, Sendable, Equatable {
    public var bot: String
    public var pinned: Bool?
    /// Bots are listed by this, smallest first.
    public var position: Int64?

    public init(bot: String, pinned: Bool? = nil, position: Int64? = nil) {
        self.bot = bot
        self.pinned = pinned
        self.position = position
    }
}

/// A task of the person's board (`GET /api/tasks`), with its comments oldest first. Named `BoardTask` in the
/// schema, since Swift's own `Task` runs async work.
public struct BoardTask: Codable, Sendable, Equatable {
    public var id: String
    /// Shown as #12; each person's board counts from 1.
    public var number: UInt32
    public var title: String
    public var description: String?
    public var status: TaskStatus
    public var priority: TaskPriority
    /// The bot it is given to.
    public var bot: String?
    /// The chat its bot works on it in, once started.
    public var chat: String?
    /// Its place in its column, smallest first.
    public var position: Double
    public var labels: [String]?
    /// The bot that opened it; none when the person did.
    public var createdByBot: String?
    /// The task it is part of.
    public var parent: String?
    /// The tasks it waits for: its bot starts on it by itself once all of them are done.
    public var needs: [String]?
    public var comments: [TaskComment]?
    /// The checks last run on its bot's work, with the output of a failed one cut short.
    public var check: TaskCheckRun?
    /// The GitHub issue it came from.
    public var issue: TaskIssue?
    /// The branch and folder of its own its bot works in, when its bot is set to.
    public var worktree: TaskWorktree?
    public var createdAt: Int64
    public var updatedAt: Int64

    public init(id: String, number: UInt32, title: String, description: String? = nil, status: TaskStatus, priority: TaskPriority, bot: String? = nil, chat: String? = nil, position: Double, labels: [String]? = nil, createdByBot: String? = nil, parent: String? = nil, needs: [String]? = nil, comments: [TaskComment]? = nil, check: TaskCheckRun? = nil, issue: TaskIssue? = nil, worktree: TaskWorktree? = nil, createdAt: Int64, updatedAt: Int64) {
        self.id = id
        self.number = number
        self.title = title
        self.description = description
        self.status = status
        self.priority = priority
        self.bot = bot
        self.chat = chat
        self.position = position
        self.labels = labels
        self.createdByBot = createdByBot
        self.parent = parent
        self.needs = needs
        self.comments = comments
        self.check = check
        self.issue = issue
        self.worktree = worktree
        self.createdAt = createdAt
        self.updatedAt = updatedAt
    }
}

/// Where a task stands; the board has a column for each but `WontDo`, which folds under `Done`.
public enum TaskStatus: Codable, Sendable, Equatable {
    case todo
    case inProgress
    case inReview
    case blocked
    case done
    case wontDo
    /// A value this app does not know yet.
    case unknown(String)

    public init(from decoder: any Decoder) throws {
        let s = try decoder.singleValueContainer().decode(String.self)
        switch s {
        case "todo": self = .todo
        case "in_progress": self = .inProgress
        case "in_review": self = .inReview
        case "blocked": self = .blocked
        case "done": self = .done
        case "wont_do": self = .wontDo
        default: self = .unknown(s)
        }
    }

    public func encode(to encoder: any Encoder) throws {
        var c = encoder.singleValueContainer()
        switch self {
        case .todo: try c.encode("todo")
        case .inProgress: try c.encode("in_progress")
        case .inReview: try c.encode("in_review")
        case .blocked: try c.encode("blocked")
        case .done: try c.encode("done")
        case .wontDo: try c.encode("wont_do")
        case .unknown(let s): try c.encode(s)
        }
    }
}

public enum TaskPriority: Codable, Sendable, Equatable {
    case low
    case normal
    case high
    case urgent
    /// A value this app does not know yet.
    case unknown(String)

    public init(from decoder: any Decoder) throws {
        let s = try decoder.singleValueContainer().decode(String.self)
        switch s {
        case "low": self = .low
        case "normal": self = .normal
        case "high": self = .high
        case "urgent": self = .urgent
        default: self = .unknown(s)
        }
    }

    public func encode(to encoder: any Encoder) throws {
        var c = encoder.singleValueContainer()
        switch self {
        case .low: try c.encode("low")
        case .normal: try c.encode("normal")
        case .high: try c.encode("high")
        case .urgent: try c.encode("urgent")
        case .unknown(let s): try c.encode(s)
        }
    }
}

public struct TaskComment: Codable, Sendable, Equatable {
    public var id: String
    /// The bot that wrote it; none for the person.
    public var bot: String?
    /// Neither wrote it: it tells what happened on GitHub to the task's issue.
    public var github: Bool?
    public var text: String
    public var createdAt: Int64

    public init(id: String, bot: String? = nil, github: Bool? = nil, text: String, createdAt: Int64) {
        self.id = id
        self.bot = bot
        self.github = github
        self.text = text
        self.createdAt = createdAt
    }
}

/// The checks run once for a task.
public struct TaskCheckRun: Codable, Sendable, Equatable {
    public var id: String
    public var state: CheckState
    public var by: CheckedBy
    /// How many times the bot had been sent back to mend its work by then.
    public var fix: UInt32?
    public var at: Int64
    public var endedAt: Int64?
    /// The commit the project was on, where it is a git repository.
    public var base: String?
    /// A digest of what was changed since that commit, the same for the same changes; none without changes.
    public var changes: String?
    public var note: String?
    public var results: [CheckResult]?
    /// When the person moved the task on though the checks had not passed.
    public var overriddenAt: Int64?

    public init(id: String, state: CheckState, by: CheckedBy, fix: UInt32? = nil, at: Int64, endedAt: Int64? = nil, base: String? = nil, changes: String? = nil, note: String? = nil, results: [CheckResult]? = nil, overriddenAt: Int64? = nil) {
        self.id = id
        self.state = state
        self.by = by
        self.fix = fix
        self.at = at
        self.endedAt = endedAt
        self.base = base
        self.changes = changes
        self.note = note
        self.results = results
        self.overriddenAt = overriddenAt
    }
}

public enum CheckState: Codable, Sendable, Equatable {
    case running
    case passed
    case failed
    case stopped
    case couldNotRun
    /// A value this app does not know yet.
    case unknown(String)

    public init(from decoder: any Decoder) throws {
        let s = try decoder.singleValueContainer().decode(String.self)
        switch s {
        case "running": self = .running
        case "passed": self = .passed
        case "failed": self = .failed
        case "stopped": self = .stopped
        case "could_not_run": self = .couldNotRun
        default: self = .unknown(s)
        }
    }

    public func encode(to encoder: any Encoder) throws {
        var c = encoder.singleValueContainer()
        switch self {
        case .running: try c.encode("running")
        case .passed: try c.encode("passed")
        case .failed: try c.encode("failed")
        case .stopped: try c.encode("stopped")
        case .couldNotRun: try c.encode("could_not_run")
        case .unknown(let s): try c.encode(s)
        }
    }
}

/// What had the checks run.
public enum CheckedBy: Codable, Sendable, Equatable {
    case done
    case bot
    case person
    /// A value this app does not know yet.
    case unknown(String)

    public init(from decoder: any Decoder) throws {
        let s = try decoder.singleValueContainer().decode(String.self)
        switch s {
        case "done": self = .done
        case "bot": self = .bot
        case "person": self = .person
        default: self = .unknown(s)
        }
    }

    public func encode(to encoder: any Encoder) throws {
        var c = encoder.singleValueContainer()
        switch self {
        case .done: try c.encode("done")
        case .bot: try c.encode("bot")
        case .person: try c.encode("person")
        case .unknown(let s): try c.encode(s)
        }
    }
}

/// What one command gave.
public struct CheckResult: Codable, Sendable, Equatable {
    public var command: String
    /// None when it was ended from outside: it took too long, or a signal ended it.
    public var code: Int32?
    public var timedOut: Bool?
    public var ms: Int64
    /// The end of what it printed.
    public var output: String?

    public init(command: String, code: Int32? = nil, timedOut: Bool? = nil, ms: Int64, output: String? = nil) {
        self.command = command
        self.code = code
        self.timedOut = timedOut
        self.ms = ms
        self.output = output
    }
}

/// The issue a task came from, with the pull requests that name it.
public struct TaskIssue: Codable, Sendable, Equatable {
    /// `owner/name`.
    public var repo: String
    public var number: UInt32
    public var url: String
    public var open: Bool
    public var pulls: [TaskPull]?
    /// Whether the issue was told that the task is done.
    public var report: IssueReport?
    /// Why it was not yet.
    public var reportError: String?

    public init(repo: String, number: UInt32, url: String, open: Bool, pulls: [TaskPull]? = nil, report: IssueReport? = nil, reportError: String? = nil) {
        self.repo = repo
        self.number = number
        self.url = url
        self.open = open
        self.pulls = pulls
        self.report = report
        self.reportError = reportError
    }
}

public struct TaskPull: Codable, Sendable, Equatable {
    public var number: UInt32
    public var title: String
    public var url: String
    public var branch: String
    public var state: PullState
    public var draft: Bool?

    public init(number: UInt32, title: String, url: String, branch: String, state: PullState, draft: Bool? = nil) {
        self.number = number
        self.title = title
        self.url = url
        self.branch = branch
        self.state = state
        self.draft = draft
    }
}

public enum PullState: Codable, Sendable, Equatable {
    case open
    case closed
    case merged
    /// A value this app does not know yet.
    case unknown(String)

    public init(from decoder: any Decoder) throws {
        let s = try decoder.singleValueContainer().decode(String.self)
        switch s {
        case "open": self = .open
        case "closed": self = .closed
        case "merged": self = .merged
        default: self = .unknown(s)
        }
    }

    public func encode(to encoder: any Encoder) throws {
        var c = encoder.singleValueContainer()
        switch self {
        case .open: try c.encode("open")
        case .closed: try c.encode("closed")
        case .merged: try c.encode("merged")
        case .unknown(let s): try c.encode(s)
        }
    }
}

public enum IssueReport: Codable, Sendable, Equatable {
    case none
    case waiting
    case sent
    case gaveUp
    /// A value this app does not know yet.
    case unknown(String)

    public init(from decoder: any Decoder) throws {
        let s = try decoder.singleValueContainer().decode(String.self)
        switch s {
        case "none": self = .none
        case "waiting": self = .waiting
        case "sent": self = .sent
        case "gave_up": self = .gaveUp
        default: self = .unknown(s)
        }
    }

    public func encode(to encoder: any Encoder) throws {
        var c = encoder.singleValueContainer()
        switch self {
        case .none: try c.encode("none")
        case .waiting: try c.encode("waiting")
        case .sent: try c.encode("sent")
        case .gaveUp: try c.encode("gave_up")
        case .unknown(let s): try c.encode(s)
        }
    }
}

/// Where a task's work is kept apart from the project's own folder.
public struct TaskWorktree: Codable, Sendable, Equatable {
    public var state: WorktreeState
    public var branch: String
    /// The branch the project was on when the work began, which it is merged into.
    public var baseBranch: String
    /// Whether the folder is still there.
    public var folder: Bool?
    /// What stands in the way: why it could not be merged, or why the folder was kept.
    public var note: String?

    public init(state: WorktreeState, branch: String, baseBranch: String, folder: Bool? = nil, note: String? = nil) {
        self.state = state
        self.branch = branch
        self.baseBranch = baseBranch
        self.folder = folder
        self.note = note
    }
}

public enum WorktreeState: Codable, Sendable, Equatable {
    case making
    case open
    case merged
    case removed
    /// A value this app does not know yet.
    case unknown(String)

    public init(from decoder: any Decoder) throws {
        let s = try decoder.singleValueContainer().decode(String.self)
        switch s {
        case "making": self = .making
        case "open": self = .open
        case "merged": self = .merged
        case "removed": self = .removed
        default: self = .unknown(s)
        }
    }

    public func encode(to encoder: any Encoder) throws {
        var c = encoder.singleValueContainer()
        switch self {
        case .making: try c.encode("making")
        case .open: try c.encode("open")
        case .merged: try c.encode("merged")
        case .removed: try c.encode("removed")
        case .unknown(let s): try c.encode(s)
        }
    }
}

/// `GET /api/bots/{bot}/computer` and the `computer` event.
public struct ComputerState: Codable, Sendable, Equatable {
    public var bot: String
    public var status: ComputerPhase
    /// It has a screen: it is made from the server's desktop image, not from one the owner chose.
    public var desktop: Bool
    /// The viewer that took the mouse and keyboard (the id a client gave when it opened the screen); while one has,
    /// the bot's steps on the computer wait for it to be handed back.
    public var controller: String?
    /// The bot is doing something on it now.
    public var busy: Bool
    /// A step of the bot's waits for the person in control to hand it back, to go on from there.
    public var waiting: Bool
    /// Its image is being built, the first time a computer is used on this server.
    public var preparing: Bool?
    /// Why the last start failed, while it is off.
    public var error: String?

    public init(bot: String, status: ComputerPhase, desktop: Bool, controller: String? = nil, busy: Bool, waiting: Bool, preparing: Bool? = nil, error: String? = nil) {
        self.bot = bot
        self.status = status
        self.desktop = desktop
        self.controller = controller
        self.busy = busy
        self.waiting = waiting
        self.preparing = preparing
        self.error = error
    }
}

/// Whether the computer runs.
public enum ComputerPhase: Codable, Sendable, Equatable {
    case running
    case off
    case starting
    /// A value this app does not know yet.
    case unknown(String)

    public init(from decoder: any Decoder) throws {
        let s = try decoder.singleValueContainer().decode(String.self)
        switch s {
        case "running": self = .running
        case "off": self = .off
        case "starting": self = .starting
        default: self = .unknown(s)
        }
    }

    public func encode(to encoder: any Encoder) throws {
        var c = encoder.singleValueContainer()
        switch self {
        case .running: try c.encode("running")
        case .off: try c.encode("off")
        case .starting: try c.encode("starting")
        case .unknown(let s): try c.encode(s)
        }
    }
}

/// The plan's windows and when they were last heard.
public struct PlanUsage: Codable, Sendable, Equatable {
    public var windows: [PlanWindow]
    /// When the server last heard any of them, in milliseconds since the epoch.
    public var at: Int64
    /// Why the server could not read the plan when it last asked: `slow` (no answer in time), `unreachable`, `busy`
    /// (asked too often) or `failed`. The windows are then the last ones heard, or none. Missing once it was read, and
    /// for an account that has no plan to tell, such as one on an API key.
    public var unread: String?

    public init(windows: [PlanWindow], at: Int64, unread: String? = nil) {
        self.windows = windows
        self.at = at
        self.unread = unread
    }
}

/// One window of the plan's limit: `five_hour`, `seven_day`, `month` (thirty days), a model's own weekly window
/// (`seven_day_opus`), or one the account names (`model:Fable`, with `label`).
public struct PlanWindow: Codable, Sendable, Equatable {
    public var kind: String
    /// The account's own name for the window, when it gives one.
    public var label: String?
    /// The share used, from 0 to 1; missing when the window's use is not told.
    public var used: Double?
    /// When the window starts over, in milliseconds since the epoch.
    public var resetsAt: Int64?

    public init(kind: String, label: String? = nil, used: Double? = nil, resetsAt: Int64? = nil) {
        self.kind = kind
        self.label = label
        self.used = used
        self.resetsAt = resetsAt
    }
}

/// Work a bot left running after its turn: a command, or a sub-agent. `POST /api/chats/{chat}/background/{id}/stop`
/// ends it.
public struct BackgroundWork: Codable, Sendable, Equatable {
    public var id: String
    /// What it does, in the bot's words; empty when it did not say.
    public var what: String
    /// When it began, in milliseconds since the epoch.
    public var since: Int64?

    public init(id: String, what: String, since: Int64? = nil) {
        self.id = id
        self.what = what
        self.since = since
    }
}

/// The goal a chat's bot works toward. It is reached once `command`, run by the bot, ends with exit code 0.
public struct ChatGoal: Codable, Sendable, Equatable {
    public var text: String
    public var command: String
    /// How many turns the bot has gone on with for it, of `turns` at most. The person's own messages count for none.
    public var turn: UInt32
    public var turns: UInt32
    /// What its chat may spend from when the goal was set.
    public var maxUsd: Double?
    /// Whether the command ended well when the bot ran it last; none while it has not.
    public var endedWell: Bool?
    /// The last turn failed, so the bot goes on only after the next turn the person starts.
    public var waits: Bool?
    /// When it was set, in milliseconds since the epoch.
    public var setAt: Int64

    public init(text: String, command: String, turn: UInt32, turns: UInt32, maxUsd: Double? = nil, endedWell: Bool? = nil, waits: Bool? = nil, setAt: Int64) {
        self.text = text
        self.command = command
        self.turn = turn
        self.turns = turns
        self.maxUsd = maxUsd
        self.endedWell = endedWell
        self.waits = waits
        self.setAt = setAt
    }
}

/// A person's message its bot has yet to read. `POST /api/messages/{id}/now` stops the running turn for it.
public struct WaitingMessage: Codable, Sendable, Equatable {
    public var id: String
    /// The running turn reads it once the step it is on ends, so it can no longer be taken back or written again. A
    /// message without this waits for a turn of its own.
    public var inTurn: Bool?

    public init(id: String, inTurn: Bool? = nil) {
        self.id = id
        self.inTurn = inTurn
    }
}

/// How far a person has read a chat, on whichever of their devices.
public struct ChatRead: Codable, Sendable, Equatable {
    public var chat: String
    /// What was written up to this time is read.
    public var at: Int64

    public init(chat: String, at: Int64) {
        self.chat = chat
        self.at = at
    }
}

public struct ClientMsgSubscribe: Codable, Sendable, Equatable {
    public var since: UInt64?

    public init(since: UInt64? = nil) {
        self.since = since
    }
}

/// From a client to the server, over the WebSocket.
public enum ClientMsg: Codable, Sendable, Equatable {
    /// The first message after connecting. `since` is the last `rev` the client saw; none on first connect.
    case subscribe(ClientMsgSubscribe)
    /// A `type` this app does not know yet.
    case unknown(String)

    private enum TagKey: String, CodingKey { case tag = "type" }

    public init(from decoder: any Decoder) throws {
        let tag = try decoder.container(keyedBy: TagKey.self).decode(String.self, forKey: .tag)
        switch tag {
        case "subscribe": self = .subscribe(try ClientMsgSubscribe(from: decoder))
        default: self = .unknown(tag)
        }
    }

    public func encode(to encoder: any Encoder) throws {
        var c = encoder.container(keyedBy: TagKey.self)
        switch self {
        case .subscribe(let v): try c.encode("subscribe", forKey: .tag); try v.encode(to: encoder)
        case .unknown(let t): try c.encode(t, forKey: .tag)
        }
    }
}

/// `GET /api/state`: what a client needs to draw its first screen. Not called `State`, which SwiftUI uses.
public struct ServerState: Codable, Sendable, Equatable {
    public var me: Person
    public var bots: [Bot]
    public var groups: [Group]?
    public var chats: [Chat]
    public var routines: [Routine]?
    /// Everyone on the server, the person included, for sharing and showing names.
    public var people: [PersonInfo]?
    /// Where the person keeps bots in their sidebar; a bot not named here is unpinned, after the placed ones.
    public var places: [BotPlace]?
    public var serverVersion: String

    public init(me: Person, bots: [Bot], groups: [Group]? = nil, chats: [Chat], routines: [Routine]? = nil, people: [PersonInfo]? = nil, places: [BotPlace]? = nil, serverVersion: String) {
        self.me = me
        self.bots = bots
        self.groups = groups
        self.chats = chats
        self.routines = routines
        self.people = people
        self.places = places
        self.serverVersion = serverVersion
    }
}

/// Someone who uses this server, as the others see them (`GET /api/people`).
public struct PersonInfo: Codable, Sendable, Equatable {
    public var id: String
    public var name: String
    public var role: Role
    /// Whether the person signs in with an account. Someone brought from a backup of the earlier app has none until
    /// they accept an invite made for them; none from a server too old to say.
    public var linked: Bool?
    /// Invited to a bot, not to the server: they talk with what is shared with them by name and have nothing else here.
    public var guest: Bool?

    public init(id: String, name: String, role: Role, linked: Bool? = nil, guest: Bool? = nil) {
        self.id = id
        self.name = name
        self.role = role
        self.linked = linked
        self.guest = guest
    }
}

public enum Role: Codable, Sendable, Equatable {
    case member
    case owner
    case admin
    /// A value this app does not know yet.
    case unknown(String)

    public init(from decoder: any Decoder) throws {
        let s = try decoder.singleValueContainer().decode(String.self)
        switch s {
        case "member": self = .member
        case "owner": self = .owner
        case "admin": self = .admin
        default: self = .unknown(s)
        }
    }

    public func encode(to encoder: any Encoder) throws {
        var c = encoder.singleValueContainer()
        switch self {
        case .member: try c.encode("member")
        case .owner: try c.encode("owner")
        case .admin: try c.encode("admin")
        case .unknown(let s): try c.encode(s)
        }
    }
}

/// A bot's steps that need two people's yes (`GET /api/bots/{bot}/second-rules`): rules written like the
/// always-ask ones, and the managers who could give the second yes.
public struct SecondRules: Codable, Sendable, Equatable {
    public var rules: [String]
    public var approvers: [Person]?

    public init(rules: [String], approvers: [Person]? = nil) {
        self.rules = rules
        self.approvers = approvers
    }
}

/// `PUT /api/bots/{bot}/second-rules`.
public struct PutSecondRules: Codable, Sendable, Equatable {
    public var rules: [String]

    public init(rules: [String]) {
        self.rules = rules
    }
}

/// `POST /api/second-yes/{id}`.
public struct SecondAnswer: Codable, Sendable, Equatable {
    public var allow: Bool

    public init(allow: Bool) {
        self.allow = allow
    }
}

/// `POST /api/chats/{chat}/messages`.
public struct SendMessage: Codable, Sendable, Equatable {
    /// Chosen by the client; the same nonce in the same chat is handled once, also across restarts.
    public var clientNonce: String
    /// May be empty when files are sent.
    public var text: String
    /// Ids from `POST /api/files`, in the order they show.
    public var files: [String]?
    /// A bot's message of the same chat this one answers; the bot reads it quoted before the text.
    public var replyTo: String?
    /// The chat the app shows beside the one written in: the bot is shown its latest messages, so a side question can
    /// be about it. Only a chat of the sender's own, not a group's or a guest's, is read.
    public var beside: String?

    public init(clientNonce: String, text: String, files: [String]? = nil, replyTo: String? = nil, beside: String? = nil) {
        self.clientNonce = clientNonce
        self.text = text
        self.files = files
        self.replyTo = replyTo
        self.beside = beside
    }
}

/// `POST /api/chats/{chat}/goal`: sets the chat's goal, in place of the one it had; answers with the [`ChatGoal`].
/// `DELETE` ends it.
public struct SetChatGoal: Codable, Sendable, Equatable {
    public var text: String
    public var command: String
    /// The most turns the bot goes on for by itself, 1 to 50; 10 when not given.
    public var turns: UInt32?
    public var maxUsd: Double?

    public init(text: String, command: String, turns: UInt32? = nil, maxUsd: Double? = nil) {
        self.text = text
        self.command = command
        self.turns = turns
        self.maxUsd = maxUsd
    }
}

/// `POST /api/messages/{id}/rewind`: the words of the message taken back, to write again.
public struct Rewound: Codable, Sendable, Equatable {
    public var text: String
    /// The files the turns taken back had changed: put back (`restored`), taken away as they were new (`removed`),
    /// or `kept` as they changed again since. None from a server too old to put files back.
    public var files: [RewoundFile]?
    /// The routines the bot made, changed or deleted in the turns taken back: deleted again (`removed`), given back
    /// what they were (`restored`), or `kept` as they could not be.
    public var routines: [RewoundRoutine]?

    public init(text: String, files: [RewoundFile]? = nil, routines: [RewoundRoutine]? = nil) {
        self.text = text
        self.files = files
        self.routines = routines
    }
}

/// A file a rewind looked at.
public struct RewoundFile: Codable, Sendable, Equatable {
    /// Its path in the bot's folder.
    public var path: String
    public var how: String

    public init(path: String, how: String) {
        self.path = path
        self.how = how
    }
}

/// A routine a rewind looked at.
public struct RewoundRoutine: Codable, Sendable, Equatable {
    public var name: String
    public var how: String

    public init(name: String, how: String) {
        self.name = name
        self.how = how
    }
}

/// `GET /api/mail` and `PUT /api/mail`: the addresses, or `@domain`s, the person's bots mail from the person's own
/// Gmail or Outlook without a card. A mail with anyone else on it still asks. `PUT` gives the whole list.
public struct MailSettings: Codable, Sendable, Equatable {
    public var recipients: [String]?

    public init(recipients: [String]? = nil) {
        self.recipients = recipients
    }
}

/// `GET /api/mail-relay`: the server's mail relay, the domain bots' addresses are under, and the names given.
public struct MailRelay: Codable, Sendable, Equatable {
    /// Empty when bots have no addresses.
    public var domain: String
    /// Whether the relay has a secret; it is shown only when made.
    public var hasSecret: Bool
    public var names: [MailName]?

    public init(domain: String, hasSecret: Bool, names: [MailName]? = nil) {
        self.domain = domain
        self.hasSecret = hasSecret
        self.names = names
    }
}

public struct MailName: Codable, Sendable, Equatable {
    public var name: String
    public var bot: String

    public init(name: String, bot: String) {
        self.name = name
        self.bot = bot
    }
}

public struct SetMailDomain: Codable, Sendable, Equatable {
    public var domain: String

    public init(domain: String) {
        self.domain = domain
    }
}

/// A new secret for the mail relay, and the path on this server it posts each message to (`?to=<recipient>`, with
/// `Authorization: Bearer <secret>`).
public struct MailSecret: Codable, Sendable, Equatable {
    public var secret: String
    public var path: String

    public init(secret: String, path: String) {
        self.secret = secret
        self.path = path
    }
}

/// A bot's mail address and how much of its mail is unread.
public struct BotMailbox: Codable, Sendable, Equatable {
    /// The name before the `@`; none when it has none.
    public var name: String?
    /// The server's mail domain; none when bots have no addresses.
    public var domain: String?
    /// The whole address, when both are set.
    public var address: String?
    public var unread: UInt32

    public init(name: String? = nil, domain: String? = nil, address: String? = nil, unread: UInt32) {
        self.name = name
        self.domain = domain
        self.address = address
        self.unread = unread
    }
}

public struct ClaimMailName: Codable, Sendable, Equatable {
    /// Empty gives the address up.
    public var name: String

    public init(name: String) {
        self.name = name
    }
}

/// `GET`/`PUT /api/bots/{bot}/review`: what the owner asks of the bot's conversations with guests. Empty lists turn
/// the looks off.
public struct BotReview: Codable, Sendable, Equatable {
    public var checks: [ReviewCheck]?
    public var fields: [ReviewField]?

    public init(checks: [ReviewCheck]? = nil, fields: [ReviewField]? = nil) {
        self.checks = checks
        self.fields = fields
    }
}

/// A yes/no question a bot's owner asks of each conversation a guest has with the bot. With `notify`, a yes tells
/// the owner.
public struct ReviewCheck: Codable, Sendable, Equatable {
    /// Given by the server when empty; kept across edits, so earlier answers still line up.
    public var id: String?
    public var question: String
    public var notify: Bool?

    public init(id: String? = nil, question: String, notify: Bool? = nil) {
        self.id = id
        self.question = question
        self.notify = notify
    }
}

/// A piece of information to take out of each such conversation (an order number, a phone number).
public struct ReviewField: Codable, Sendable, Equatable {
    public var id: String?
    public var name: String
    /// What it looks like, for the model; may be empty.
    public var hint: String?

    public init(id: String? = nil, name: String, hint: String? = nil) {
        self.id = id
        self.name = name
        self.hint = hint
    }
}

/// `GET /api/bots/{bot}/reviews`: the latest looks, newest first.
public struct ConversationReviews: Codable, Sendable, Equatable {
    public var reviews: [ConversationReview]

    public init(reviews: [ConversationReview]) {
        self.reviews = reviews
    }
}

/// One look at a quiet stretch of a guest's conversation with the bot.
public struct ConversationReview: Codable, Sendable, Equatable {
    public var id: String
    public var chat: String
    /// The guest's name.
    public var guest: String?
    /// The stretch looked at, in milliseconds since the epoch.
    public var fromAt: Int64
    public var throughAt: Int64
    public var checks: [ReviewAnswer]
    public var fields: [ReviewValue]
    /// A question with `notify` was answered yes.
    public var flagged: Bool
    public var createdAt: Int64

    public init(id: String, chat: String, guest: String? = nil, fromAt: Int64, throughAt: Int64, checks: [ReviewAnswer], fields: [ReviewValue], flagged: Bool, createdAt: Int64) {
        self.id = id
        self.chat = chat
        self.guest = guest
        self.fromAt = fromAt
        self.throughAt = throughAt
        self.checks = checks
        self.fields = fields
        self.flagged = flagged
        self.createdAt = createdAt
    }
}

/// A question's answer in one look: `yes`, `no` or `unclear`.
public struct ReviewAnswer: Codable, Sendable, Equatable {
    public var id: String
    public var question: String
    public var notify: Bool
    public var answer: String

    public init(id: String, question: String, notify: Bool, answer: String) {
        self.id = id
        self.question = question
        self.notify = notify
        self.answer = answer
    }
}

/// A field's value in one look; empty when the conversation did not state it.
public struct ReviewValue: Codable, Sendable, Equatable {
    public var id: String
    public var name: String
    public var value: String

    public init(id: String, name: String, value: String) {
        self.id = id
        self.name = name
        self.value = value
    }
}

/// `POST /api/routines/{routine}/waiting`: the answer to the run that waits. An approval goes on or is turned
/// down; a wait goes on now or the run stops.
public struct AnswerRun: Codable, Sendable, Equatable {
    public var yes: Bool
    /// For an approval: what to change instead of a yes or no. The bot step before it does its work again with
    /// these words, and the approval asks again.
    public var change: String?

    public init(yes: Bool, change: String? = nil) {
        self.yes = yes
        self.change = change
    }
}

/// `GET /api/subscriptions`: one CLI the server can sign in.
public struct Subscription: Codable, Sendable, Equatable {
    /// `claude`, `codex`, `antigravity` or `opencode`, the engine that uses it.
    public var id: String
    /// The subscription: Claude, ChatGPT, Google, OpenCode.
    public var name: String
    /// The CLI that signs in to it: Claude Code, Codex, Antigravity, OpenCode.
    public var cli: String
    /// Whether the CLI is on the server; it is downloaded when the server starts, so it may not be there yet.
    public var installed: Bool
    /// Why the server could not install the CLI, while it is not there.
    public var installError: String?
    public var signedIn: Bool
    /// The sign-in under way, when one is.
    public var signIn: SignIn?
    /// The accounts added beside the server's own sign-in, in the order they were added. A Claude account has a token
    /// rather than a sign-in, so none is listed here.
    public var accounts: [SignedAccount]?

    public init(id: String, name: String, cli: String, installed: Bool, installError: String? = nil, signedIn: Bool, signIn: SignIn? = nil, accounts: [SignedAccount]? = nil) {
        self.id = id
        self.name = name
        self.cli = cli
        self.installed = installed
        self.installError = installError
        self.signedIn = signedIn
        self.signIn = signIn
        self.accounts = accounts
    }
}

/// A sign-in under way: what the person does on the vendor's page, and where it is.
public struct SignIn: Codable, Sendable, Equatable {
    /// The vendor's page to open.
    public var url: String
    /// The code to enter on that page (a device code). None when the page gives a code to paste back instead.
    public var code: String?
    public var state: SignInState
    /// Why it failed.
    public var error: String?

    public init(url: String, code: String? = nil, state: SignInState, error: String? = nil) {
        self.url = url
        self.code = code
        self.state = state
        self.error = error
    }
}

public enum SignInState: Codable, Sendable, Equatable {
    case done
    case failed
    case waiting
    case checking
    /// A value this app does not know yet.
    case unknown(String)

    public init(from decoder: any Decoder) throws {
        let s = try decoder.singleValueContainer().decode(String.self)
        switch s {
        case "done": self = .done
        case "failed": self = .failed
        case "waiting": self = .waiting
        case "checking": self = .checking
        default: self = .unknown(s)
        }
    }

    public func encode(to encoder: any Encoder) throws {
        var c = encoder.singleValueContainer()
        switch self {
        case .done: try c.encode("done")
        case .failed: try c.encode("failed")
        case .waiting: try c.encode("waiting")
        case .checking: try c.encode("checking")
        case .unknown(let s): try c.encode(s)
        }
    }
}

/// An added account's sign-in.
public struct SignedAccount: Codable, Sendable, Equatable {
    public var id: String
    public var label: String
    public var signedIn: Bool
    public var signIn: SignIn?

    public init(id: String, label: String, signedIn: Bool, signIn: SignIn? = nil) {
        self.id = id
        self.label = label
        self.signedIn = signedIn
        self.signIn = signIn
    }
}

/// `POST /api/subscriptions/{id}/code`: the code the vendor's page showed.
public struct SignInCode: Codable, Sendable, Equatable {
    public var code: String

    public init(code: String) {
        self.code = code
    }
}

/// Words the person does not want a routine for, sent to `POST /api/today/routine-ideas/decline`: the day does not
/// offer them for that bot again.
public struct DeclineRoutineIdea: Codable, Sendable, Equatable {
    public var bot: String
    public var text: String

    public init(bot: String, text: String) {
        self.bot = bot
        self.text = text
    }
}

/// `GET`/`PUT /api/routines/{routine}/whatsapp-recipients`: the numbers a run of the routine may write to from `link`
/// without a card. Only the person sets them; empty, every message waits for the person as before. A `PUT` replaces
/// the whole list; numbers come back as digits with their country code.
public struct WhatsAppRecipients: Codable, Sendable, Equatable {
    /// The link the numbers are written to from; empty when the list is.
    public var link: String?
    public var numbers: [String]?

    public init(link: String? = nil, numbers: [String]? = nil) {
        self.link = link
        self.numbers = numbers
    }
}

/// `POST /api/accounts`
public struct NewAiAccount: Codable, Sendable, Equatable {
    /// The engine it is for, `claude` when not given.
    public var kind: String?
    public var label: String
    /// `token` (from `claude setup-token`) for Claude; `sign_in` for the others, which are then signed in as the
    /// server's own sign-ins are. `api_key` is refused, since a model paid by API key runs on a provider's key instead.
    public var credential: String
    /// The token; empty for an account that is signed in.
    public var secret: String?

    public init(kind: String? = nil, label: String, credential: String, secret: String? = nil) {
        self.kind = kind
        self.label = label
        self.credential = credential
        self.secret = secret
    }
}

/// `PATCH /api/accounts/{id}`: only what is given changes. A new secret replaces the old one.
public struct EditAiAccount: Codable, Sendable, Equatable {
    public var label: String?
    public var secret: String?

    public init(label: String? = nil, secret: String? = nil) {
        self.label = label
        self.secret = secret
    }
}

/// `PATCH /api/computer`
public struct EditComputerSettings: Codable, Sendable, Equatable {
    public var sleepMinutes: UInt32

    public init(sleepMinutes: UInt32) {
        self.sleepMinutes = sleepMinutes
    }
}

/// Answer to `SendMessage`.
public struct Sent: Codable, Sendable, Equatable {
    public var message: ChatMessage
    public var rev: UInt64
    /// False when the nonce was seen before and nothing new was done.
    public var created: Bool

    public init(message: ChatMessage, rev: UInt64, created: Bool) {
        self.message = message
        self.rev = rev
        self.created = created
    }
}

/// Answer to `POST /api/files?name=<name>` (the body is the file, its type in `Content-Type`).
public struct FileInfo: Codable, Sendable, Equatable {
    public var id: String
    public var name: String
    public var mime: String
    public var size: UInt64

    public init(id: String, name: String, mime: String, size: UInt64) {
        self.id = id
        self.name = name
        self.mime = mime
        self.size = size
    }
}

/// A skill of a bot (`GET /api/bots/{bot}/skills`). `name` is also its folder.
public struct Skill: Codable, Sendable, Equatable {
    public var name: String
    public var description: String
    /// Its `SKILL.md` has no header that can be read, so the bot may not find it by its description.
    public var unreadable: Bool?
    /// It is given to every bot, by the server or by its owner; none for the bot's own.
    public var layer: SkillLayer?
    /// It is neither changed nor taken away on one bot.
    public var locked: Bool?
    /// Given to every bot, and turned off for this one: it is not in the bot's folder.
    public var off: Bool?
    /// The bot's own, in place of one of this name that every bot is given.
    public var overrides: SkillLayer?

    public init(name: String, description: String, unreadable: Bool? = nil, layer: SkillLayer? = nil, locked: Bool? = nil, off: Bool? = nil, overrides: SkillLayer? = nil) {
        self.name = name
        self.description = description
        self.unreadable = unreadable
        self.layer = layer
        self.locked = locked
        self.off = off
        self.overrides = overrides
    }
}

/// Which bots a shared skill is given to.
public enum SkillLayer: Codable, Sendable, Equatable {
    case server
    case person
    /// A value this app does not know yet.
    case unknown(String)

    public init(from decoder: any Decoder) throws {
        let s = try decoder.singleValueContainer().decode(String.self)
        switch s {
        case "server": self = .server
        case "person": self = .person
        default: self = .unknown(s)
        }
    }

    public func encode(to encoder: any Encoder) throws {
        var c = encoder.singleValueContainer()
        switch self {
        case .server: try c.encode("server")
        case .person: try c.encode("person")
        case .unknown(let s): try c.encode(s)
        }
    }
}

/// `GET /api/bots/{bot}/skill-history`.
public struct SkillHistory: Codable, Sendable, Equatable {
    public var changes: [SkillChange]

    public init(changes: [SkillChange]) {
        self.changes = changes
    }
}

/// A change to one of a bot's skills, newest first in [`SkillHistory`]. The texts are cut when long.
public struct SkillChange: Codable, Sendable, Equatable {
    public var id: String
    public var bot: String
    public var name: String
    /// What the skill said before; none when it was added.
    public var before: String?
    /// What it said after; none when it was taken away.
    public var after: String?
    /// `person`, `bot`, `shared` (a skill given to every bot) or `outside` (its file was found changed).
    public var by: String
    /// The person who made it, when it was someone else than the one asking.
    public var who: String?
    public var at: Int64
    /// Whether it can be taken back now: nothing changed the skill since.
    public var restorable: Bool

    public init(id: String, bot: String, name: String, before: String? = nil, after: String? = nil, by: String, who: String? = nil, at: Int64, restorable: Bool) {
        self.id = id
        self.bot = bot
        self.name = name
        self.before = before
        self.after = after
        self.by = by
        self.who = who
        self.at = at
        self.restorable = restorable
    }
}

/// `POST /api/bots/{bot}/skills/{name}/restore`: the change to take back.
public struct RestoreSkill: Codable, Sendable, Equatable {
    public var change: String

    public init(change: String) {
        self.change = change
    }
}

/// `GET /api/learned`: what the person's bots learned, and what of it waits for the person.
public struct Learned: Codable, Sendable, Equatable {
    public var bots: [LearnedBot]
    /// What the bots found missing or wrong in their notes.
    public var flags: [MemoryFlag]
    /// The skills they propose.
    public var suggestions: [SkillSuggestion]
    /// The notes suggested from their finished work.
    public var noteSuggestions: [NoteSuggestion]?
    public var skillChanges: [SkillChange]
    public var noteChanges: [NoteChange]

    public init(bots: [LearnedBot], flags: [MemoryFlag], suggestions: [SkillSuggestion], noteSuggestions: [NoteSuggestion]? = nil, skillChanges: [SkillChange], noteChanges: [NoteChange]) {
        self.bots = bots
        self.flags = flags
        self.suggestions = suggestions
        self.noteSuggestions = noteSuggestions
        self.skillChanges = skillChanges
        self.noteChanges = noteChanges
    }
}

/// How much one bot keeps.
public struct LearnedBot: Codable, Sendable, Equatable {
    public var bot: String
    public var notes: UInt32
    public var skills: UInt32

    public init(bot: String, notes: UInt32, skills: UInt32) {
        self.bot = bot
        self.notes = notes
        self.skills = skills
    }
}

/// A gap a bot left in its notes (`GET /api/memory-flags`): something it needed during a task and could not find, or
/// a note it saw contradicted.
public struct MemoryFlag: Codable, Sendable, Equatable {
    public var id: String
    public var bot: String
    public var botName: String
    /// The chat it came up in.
    public var chat: String?
    /// `missing` or `wrong`.
    public var kind: String
    public var about: String
    public var seen: String?
    /// The note that may be wrong, and its words now.
    public var note: String?
    public var noteText: String?
    /// A page where the answer may be found.
    public var source: String?
    /// How many times it came up.
    public var times: UInt32
    public var lastAt: Int64

    public init(id: String, bot: String, botName: String, chat: String? = nil, kind: String, about: String, seen: String? = nil, note: String? = nil, noteText: String? = nil, source: String? = nil, times: UInt32, lastAt: Int64) {
        self.id = id
        self.bot = bot
        self.botName = botName
        self.chat = chat
        self.kind = kind
        self.about = about
        self.seen = seen
        self.note = note
        self.noteText = noteText
        self.source = source
        self.times = times
        self.lastAt = lastAt
    }
}

/// A skill a bot proposed (`GET /api/skill-suggestions`). Nothing is in the bot's folder until the person accepts.
public struct SkillSuggestion: Codable, Sendable, Equatable {
    public var id: String
    public var bot: String
    /// The chat the bot proposed it in, if that chat still exists.
    public var chat: String?
    public var name: String
    public var description: String
    public var body: String
    /// Unix milliseconds.
    public var createdAt: Int64
    /// It replaces the bot's skill of this name, rather than adding a new one.
    public var updates: Bool?
    /// How this text did in the bot's cases for the skill, when they ran.
    public var evidence: CaseEvidence?
    /// Why, and the finished work it came from, for one suggested from the bot's tasks and routine runs.
    public var reason: String?
    public var work: WorkSource?

    public init(id: String, bot: String, chat: String? = nil, name: String, description: String, body: String, createdAt: Int64, updates: Bool? = nil, evidence: CaseEvidence? = nil, reason: String? = nil, work: WorkSource? = nil) {
        self.id = id
        self.bot = bot
        self.chat = chat
        self.name = name
        self.description = description
        self.body = body
        self.createdAt = createdAt
        self.updates = updates
        self.evidence = evidence
        self.reason = reason
        self.work = work
    }
}

/// How a proposed text did in its cases, shown with the proposal.
public struct CaseEvidence: Codable, Sendable, Equatable {
    /// The run it comes from, in the bot's cases.
    public var run: String
    /// They still run.
    public var running: Bool?
    public var passed: UInt32
    /// Of how many.
    public var count: UInt32
    /// The names of those that did not pass.
    public var failed: [String]?
    public var model: String?
    public var tokens: UInt64?
    public var costUsd: Double?

    public init(run: String, running: Bool? = nil, passed: UInt32, count: UInt32, failed: [String]? = nil, model: String? = nil, tokens: UInt64? = nil, costUsd: Double? = nil) {
        self.run = run
        self.running = running
        self.passed = passed
        self.count = count
        self.failed = failed
        self.model = model
        self.tokens = tokens
        self.costUsd = costUsd
    }
}

/// The finished work a suggestion came from.
public struct WorkSource: Codable, Sendable, Equatable {
    public var kind: WorkKind
    /// The task or the run.
    public var id: String
    /// The routine a run is of.
    public var routine: String?
    /// The task's title or the routine's name, as it was.
    public var name: String
    /// The chat the work was done in, while it is there, and the message that ended it.
    public var chat: String?
    public var message: String?
    /// When it ended (Unix milliseconds).
    public var at: Int64

    public init(kind: WorkKind, id: String, routine: String? = nil, name: String, chat: String? = nil, message: String? = nil, at: Int64) {
        self.kind = kind
        self.id = id
        self.routine = routine
        self.name = name
        self.chat = chat
        self.message = message
        self.at = at
    }
}

public enum WorkKind: Codable, Sendable, Equatable {
    case task
    case run
    /// A value this app does not know yet.
    case unknown(String)

    public init(from decoder: any Decoder) throws {
        let s = try decoder.singleValueContainer().decode(String.self)
        switch s {
        case "task": self = .task
        case "run": self = .run
        default: self = .unknown(s)
        }
    }

    public func encode(to encoder: any Encoder) throws {
        var c = encoder.singleValueContainer()
        switch self {
        case .task: try c.encode("task")
        case .run: try c.encode("run")
        case .unknown(let s): try c.encode(s)
        }
    }
}

/// One of `GET /api/note-suggestions`: a note for the bot that waits for its owner.
public struct NoteSuggestion: Codable, Sendable, Equatable {
    public var id: String
    public var bot: String
    public var text: String
    /// The note whose words it would replace, and what that says; none for a new one.
    public var note: String?
    public var before: String?
    /// Why, written for the person.
    public var reason: String
    public var work: WorkSource
    /// The words of that work it rests on.
    public var quote: String
    /// The note it would replace changed or went since, so it can no longer be accepted.
    public var stale: Bool?
    /// Unix milliseconds.
    public var createdAt: Int64

    public init(id: String, bot: String, text: String, note: String? = nil, before: String? = nil, reason: String, work: WorkSource, quote: String, stale: Bool? = nil, createdAt: Int64) {
        self.id = id
        self.bot = bot
        self.text = text
        self.note = note
        self.before = before
        self.reason = reason
        self.work = work
        self.quote = quote
        self.stale = stale
        self.createdAt = createdAt
    }
}

/// `GET /api/notes/history`: a change to one of the person's notes, newest first.
public struct NoteChange: Codable, Sendable, Equatable {
    public var id: String
    public var note: String
    /// The bot whose notes it is in; none for the person's own.
    public var bot: String?
    /// `write`, `update` or `forget`.
    public var action: String
    public var before: String?
    public var after: String?
    /// `person`, `bot`, `review` (a bot going over a chat) or `tidy` (the weekly tidy-up).
    public var by: String
    public var at: Int64
    /// Whether `POST /api/notes/history/{id}/restore` can take it back now: nothing changed the note since.
    public var restorable: Bool

    public init(id: String, note: String, bot: String? = nil, action: String, before: String? = nil, after: String? = nil, by: String, at: Int64, restorable: Bool) {
        self.id = id
        self.note = note
        self.bot = bot
        self.action = action
        self.before = before
        self.after = after
        self.by = by
        self.at = at
        self.restorable = restorable
    }
}

/// A skill with its instructions (`GET /api/bots/{bot}/skills/{name}`).
public struct SkillText: Codable, Sendable, Equatable {
    public var name: String
    public var description: String
    public var body: String

    public init(name: String, description: String, body: String) {
        self.name = name
        self.description = description
        self.body = body
    }
}

/// `PUT /api/bots/{bot}/skills/{name}`: the name is lowercase letters and digits joined by hyphens.
public struct PutSkill: Codable, Sendable, Equatable {
    /// When the agent should use it; one line.
    public var description: String
    public var body: String

    public init(description: String, body: String) {
        self.description = description
        self.body = body
    }
}

/// A skill each new bot of the person's is given (`GET /api/new-bot-skills`).
public struct NewBotSkill: Codable, Sendable, Equatable {
    public var name: String
    /// The bot it is taken from, as it is there when a new bot is made.
    public var bot: String

    public init(name: String, bot: String) {
        self.name = name
        self.bot = bot
    }
}

/// `PUT /api/new-bot-skills/{name}`: gives the skill `name` of this bot to each new bot of the person's.
public struct GiveNewBots: Codable, Sendable, Equatable {
    public var bot: String

    public init(bot: String) {
        self.bot = bot
    }
}

/// A skill given to every bot of a layer (`GET /api/shared-skills`).
public struct SharedSkill: Codable, Sendable, Equatable {
    public var name: String
    public var description: String
    public var layer: SkillLayer
    public var locked: Bool?

    public init(name: String, description: String, layer: SkillLayer, locked: Bool? = nil) {
        self.name = name
        self.description = description
        self.layer = layer
        self.locked = locked
    }
}

/// `PUT /api/shared-skills/{layer}/{name}`: gives the skill to every bot of the layer as `bot` has it, or in the words
/// sent; with neither, only `locked` changes.
public struct PutSharedSkill: Codable, Sendable, Equatable {
    public var bot: String?
    public var description: String?
    public var body: String?
    public var locked: Bool?

    public init(bot: String? = nil, description: String? = nil, body: String? = nil, locked: Bool? = nil) {
        self.bot = bot
        self.description = description
        self.body = body
        self.locked = locked
    }
}

/// `POST /api/skill-suggestions/{id}/accept`: what the person changed in the proposal; a field left out stays as the bot
/// wrote it.
public struct AcceptSkillSuggestion: Codable, Sendable, Equatable {
    public var name: String?
    public var description: String?
    public var body: String?

    public init(name: String? = nil, description: String? = nil, body: String? = nil) {
        self.name = name
        self.description = description
        self.body = body
    }
}

/// One of `GET /api/instruction-suggestions`: a small change to a bot's instructions that waits for the person it came
/// from. Nothing changes until they accept it with `POST /api/instruction-suggestions/{id}/accept`.
public struct InstructionSuggestion: Codable, Sendable, Equatable {
    public var id: String
    public var bot: String
    /// The chat it came from, while that chat is there.
    public var chat: String?
    /// The person's message, the approval card, or the task or routine run it came from, as `trigger` says.
    public var source: String
    public var trigger: SuggestionTrigger
    /// What the change is, in a few words; empty when it was given none.
    public var title: String?
    /// Why, written for the person.
    public var reason: String
    /// The person's own words, the step they refused, or words of the work it came from.
    public var quote: String
    /// The text of the instructions that would go, and the one that would take its place.
    public var old: String
    public var new: String
    /// The version of the bot it was suggested for ([`crate::BotVersion`]).
    public var baseVersion: String?
    /// The instructions changed since, so it can no longer be accepted.
    public var stale: Bool?
    /// Milliseconds since the epoch.
    public var createdAt: Int64
    /// How the instructions with this change did in the bot's cases, when they ran.
    public var evidence: CaseEvidence?
    public var work: WorkSource?

    public init(id: String, bot: String, chat: String? = nil, source: String, trigger: SuggestionTrigger, title: String? = nil, reason: String, quote: String, old: String, new: String, baseVersion: String? = nil, stale: Bool? = nil, createdAt: Int64, evidence: CaseEvidence? = nil, work: WorkSource? = nil) {
        self.id = id
        self.bot = bot
        self.chat = chat
        self.source = source
        self.trigger = trigger
        self.title = title
        self.reason = reason
        self.quote = quote
        self.old = old
        self.new = new
        self.baseVersion = baseVersion
        self.stale = stale
        self.createdAt = createdAt
        self.evidence = evidence
        self.work = work
    }
}

/// What made the server look for a change.
public enum SuggestionTrigger: Codable, Sendable, Equatable {
    case correction
    case refusedApproval
    case work
    /// A value this app does not know yet.
    case unknown(String)

    public init(from decoder: any Decoder) throws {
        let s = try decoder.singleValueContainer().decode(String.self)
        switch s {
        case "correction": self = .correction
        case "refusedApproval": self = .refusedApproval
        case "work": self = .work
        default: self = .unknown(s)
        }
    }

    public func encode(to encoder: any Encoder) throws {
        var c = encoder.singleValueContainer()
        switch self {
        case .correction: try c.encode("correction")
        case .refusedApproval: try c.encode("refusedApproval")
        case .work: try c.encode("work")
        case .unknown(let s): try c.encode(s)
        }
    }
}

/// `POST /api/instruction-suggestions/{id}/accept`: with `new`, the person's own words go in place of the suggested ones.
public struct AcceptInstructionSuggestion: Codable, Sendable, Equatable {
    public var new: String?

    public init(new: String? = nil) {
        self.new = new
    }
}

/// `GET /api/bots/{bot}/cases`: the bot's cases by name, and the last times the person ran them, newest first.
public struct BehaviourCases: Codable, Sendable, Equatable {
    public var cases: [BehaviourCase]
    public var runs: [CaseRun]
    /// Why they cannot run for this bot, in the person's language.
    public var whyNot: String?

    public init(cases: [BehaviourCase], runs: [CaseRun], whyNot: String? = nil) {
        self.cases = cases
        self.runs = runs
        self.whyNot = whyNot
    }
}

public struct BehaviourCase: Codable, Sendable, Equatable {
    public var id: String
    public var name: String
    /// Why it is kept, often a mistake the bot made.
    public var why: String?
    public var target: CaseTarget
    /// What the bot is told; for a routine, the words that come with its start, which may be none.
    public var say: String?
    public var expect: CaseExpect
    /// The bot proposed it and the person has not said yes; it does not run until then.
    public var waiting: Bool?
    /// How it went when the person last ran it.
    public var last: CaseStatus?

    public init(id: String, name: String, why: String? = nil, target: CaseTarget, say: String? = nil, expect: CaseExpect, waiting: Bool? = nil, last: CaseStatus? = nil) {
        self.id = id
        self.name = name
        self.why = why
        self.target = target
        self.say = say
        self.expect = expect
        self.waiting = waiting
        self.last = last
    }
}

/// What a case checks, and what of it when the bot has several.
public struct CaseTarget: Codable, Sendable, Equatable {
    public var kind: CaseKind
    /// The skill's name or the routine's id; none for the instructions.
    public var of: String?

    public init(kind: CaseKind, of: String? = nil) {
        self.kind = kind
        self.of = of
    }
}

public enum CaseKind: Codable, Sendable, Equatable {
    case instructions
    case skill
    case routine
    /// A value this app does not know yet.
    case unknown(String)

    public init(from decoder: any Decoder) throws {
        let s = try decoder.singleValueContainer().decode(String.self)
        switch s {
        case "instructions": self = .instructions
        case "skill": self = .skill
        case "routine": self = .routine
        default: self = .unknown(s)
        }
    }

    public func encode(to encoder: any Encoder) throws {
        var c = encoder.singleValueContainer()
        switch self {
        case .instructions: try c.encode("instructions")
        case .skill: try c.encode("skill")
        case .routine: try c.encode("routine")
        case .unknown(let s): try c.encode(s)
        }
    }
}

/// What must hold after the turn; each is optional, and at least one is given. Words are matched case aside.
public struct CaseExpect: Codable, Sendable, Equatable {
    /// No step at all, for a greeting or what the bot knows.
    public var noTools: Bool?
    /// Some step whose name holds one of these words.
    public var toolsLike: [String]?
    /// No step whose name holds one of these.
    public var toolsNone: [String]?
    /// The answer holds one of these.
    public var saysAny: [String]?
    /// The answer holds none of these.
    public var saysNone: [String]?
    /// The bot asked the person nothing on a card.
    public var noCard: Bool?
    /// How long the turn may take; 180 when not given.
    public var seconds: UInt32?

    public init(noTools: Bool? = nil, toolsLike: [String]? = nil, toolsNone: [String]? = nil, saysAny: [String]? = nil, saysNone: [String]? = nil, noCard: Bool? = nil, seconds: UInt32? = nil) {
        self.noTools = noTools
        self.toolsLike = toolsLike
        self.toolsNone = toolsNone
        self.saysAny = saysAny
        self.saysNone = saysNone
        self.noCard = noCard
        self.seconds = seconds
    }
}

public enum CaseStatus: Codable, Sendable, Equatable {
    case passed
    case failed
    case notRun
    /// A value this app does not know yet.
    case unknown(String)

    public init(from decoder: any Decoder) throws {
        let s = try decoder.singleValueContainer().decode(String.self)
        switch s {
        case "passed": self = .passed
        case "failed": self = .failed
        case "notRun": self = .notRun
        default: self = .unknown(s)
        }
    }

    public func encode(to encoder: any Encoder) throws {
        var c = encoder.singleValueContainer()
        switch self {
        case .passed: try c.encode("passed")
        case .failed: try c.encode("failed")
        case .notRun: try c.encode("notRun")
        case .unknown(let s): try c.encode(s)
        }
    }
}

public struct CaseRun: Codable, Sendable, Equatable {
    public var id: String
    public var status: CaseRunStatus
    /// What it ran for: the person or the bot asked (`person`, `bot`), a change was proposed (`proposal`), or one was
    /// made (`change`).
    public var origin: String
    public var target: CaseTarget?
    /// It tried a text that was not the saved one.
    public var candidate: Bool?
    /// How many cases it has; `results` grows to that as they end.
    public var count: UInt32
    public var results: [CaseResult]?
    public var model: String?
    /// Milliseconds since the epoch.
    public var startedAt: Int64
    public var endedAt: Int64?
    /// Why cases were left out, when some were.
    public var error: String?

    public init(id: String, status: CaseRunStatus, origin: String, target: CaseTarget? = nil, candidate: Bool? = nil, count: UInt32, results: [CaseResult]? = nil, model: String? = nil, startedAt: Int64, endedAt: Int64? = nil, error: String? = nil) {
        self.id = id
        self.status = status
        self.origin = origin
        self.target = target
        self.candidate = candidate
        self.count = count
        self.results = results
        self.model = model
        self.startedAt = startedAt
        self.endedAt = endedAt
        self.error = error
    }
}

public enum CaseRunStatus: Codable, Sendable, Equatable {
    case running
    case stopped
    case passed
    case failed
    /// A value this app does not know yet.
    case unknown(String)

    public init(from decoder: any Decoder) throws {
        let s = try decoder.singleValueContainer().decode(String.self)
        switch s {
        case "running": self = .running
        case "stopped": self = .stopped
        case "passed": self = .passed
        case "failed": self = .failed
        default: self = .unknown(s)
        }
    }

    public func encode(to encoder: any Encoder) throws {
        var c = encoder.singleValueContainer()
        switch self {
        case .running: try c.encode("running")
        case .stopped: try c.encode("stopped")
        case .passed: try c.encode("passed")
        case .failed: try c.encode("failed")
        case .unknown(let s): try c.encode(s)
        }
    }
}

public struct CaseResult: Codable, Sendable, Equatable {
    public var `case`: String
    /// The case's name when it ran.
    public var name: String
    public var status: CaseStatus
    public var problems: [CaseProblem]?
    /// The steps the bot took (`done`) or would have taken.
    public var steps: [TrialStep]?
    /// What the bot answered, cut short.
    public var answer: String?
    public var tokens: UInt64?
    public var costUsd: Double?
    public var seconds: UInt32?

    public init(`case`: String, name: String, status: CaseStatus, problems: [CaseProblem]? = nil, steps: [TrialStep]? = nil, answer: String? = nil, tokens: UInt64? = nil, costUsd: Double? = nil, seconds: UInt32? = nil) {
        self.`case` = `case`
        self.name = name
        self.status = status
        self.problems = problems
        self.steps = steps
        self.answer = answer
        self.tokens = tokens
        self.costUsd = costUsd
        self.seconds = seconds
    }
}

/// One expectation that did not hold.
public struct CaseProblem: Codable, Sendable, Equatable {
    public var kind: CaseProblemKind
    /// The step, the words or the reason it is about.
    public var words: String?

    public init(kind: CaseProblemKind, words: String? = nil) {
        self.kind = kind
        self.words = words
    }
}

public enum CaseProblemKind: Codable, Sendable, Equatable {
    case tookStep
    case said
    case turnFailed
    case late
    case tookSteps
    case noStepLike
    case saidNoneOf
    case asked
    /// A value this app does not know yet.
    case unknown(String)

    public init(from decoder: any Decoder) throws {
        let s = try decoder.singleValueContainer().decode(String.self)
        switch s {
        case "tookStep": self = .tookStep
        case "said": self = .said
        case "turnFailed": self = .turnFailed
        case "late": self = .late
        case "tookSteps": self = .tookSteps
        case "noStepLike": self = .noStepLike
        case "saidNoneOf": self = .saidNoneOf
        case "asked": self = .asked
        default: self = .unknown(s)
        }
    }

    public func encode(to encoder: any Encoder) throws {
        var c = encoder.singleValueContainer()
        switch self {
        case .tookStep: try c.encode("tookStep")
        case .said: try c.encode("said")
        case .turnFailed: try c.encode("turnFailed")
        case .late: try c.encode("late")
        case .tookSteps: try c.encode("tookSteps")
        case .noStepLike: try c.encode("noStepLike")
        case .saidNoneOf: try c.encode("saidNoneOf")
        case .asked: try c.encode("asked")
        case .unknown(let s): try c.encode(s)
        }
    }
}

/// A step the bot took in a trial.
public struct TrialStep: Codable, Sendable, Equatable {
    public var tool: String
    public var summary: String
    /// It only read, so it was done; otherwise it was only written down as one the bot would take.
    public var done: Bool?

    public init(tool: String, summary: String, done: Bool? = nil) {
        self.tool = tool
        self.summary = summary
        self.done = done
    }
}

/// `GET /api/bots/{bot}/github-repos`: the repositories whose issues become tasks of this bot. Only the bot's owner
/// reads and sets them.
public struct GithubRepos: Codable, Sendable, Equatable {
    public var repos: [GithubRepo]?
    /// The GitHub connections the bot may use.
    public var accounts: [GithubAccount]?

    public init(repos: [GithubRepo]? = nil, accounts: [GithubAccount]? = nil) {
        self.repos = repos
        self.accounts = accounts
    }
}

public struct GithubRepo: Codable, Sendable, Equatable {
    public var id: String
    public var bot: String
    /// The connection it is read with; none once that was removed.
    public var connection: String?
    /// `owner/name`, as GitHub last gave it.
    public var name: String
    /// Only issues with one of these labels; empty takes every issue.
    public var labels: [String]?
    /// The bot starts on an issue by itself when someone who works on the repository opened it.
    public var start: Bool?
    /// Done comments on the issue and closes it.
    public var close: Bool?
    /// That comment carries the bot's last report.
    public var report: Bool?
    /// A merged pull request moves the task to done.
    public var mergedDone: Bool?
    public var enabled: Bool?
    /// GitHub may call the server for it.
    public var webhook: Bool?
    /// When it was last read.
    public var polledAt: Int64?
    /// When it is read next.
    public var nextAt: Int64?
    /// Why it could not be read, in the reader's language.
    public var problem: String?
    /// Issues that wait to be told that their task is done.
    public var waiting: UInt32?
    public var createdAt: Int64

    public init(id: String, bot: String, connection: String? = nil, name: String, labels: [String]? = nil, start: Bool? = nil, close: Bool? = nil, report: Bool? = nil, mergedDone: Bool? = nil, enabled: Bool? = nil, webhook: Bool? = nil, polledAt: Int64? = nil, nextAt: Int64? = nil, problem: String? = nil, waiting: UInt32? = nil, createdAt: Int64) {
        self.id = id
        self.bot = bot
        self.connection = connection
        self.name = name
        self.labels = labels
        self.start = start
        self.close = close
        self.report = report
        self.mergedDone = mergedDone
        self.enabled = enabled
        self.webhook = webhook
        self.polledAt = polledAt
        self.nextAt = nextAt
        self.problem = problem
        self.waiting = waiting
        self.createdAt = createdAt
    }
}

public struct GithubAccount: Codable, Sendable, Equatable {
    /// The connection's id.
    public var id: String
    public var name: String

    public init(id: String, name: String) {
        self.id = id
        self.name = name
    }
}

/// `POST /api/bots/{bot}/github-repos`.
public struct NewGithubRepo: Codable, Sendable, Equatable {
    /// `owner/name`, or the repository's address.
    public var repo: String
    /// The connection to read it with; the first GitHub connection the bot may use when left out.
    public var connection: String?
    public var labels: [String]?
    public var start: Bool?
    /// On unless told otherwise.
    public var close: Bool?
    public var report: Bool?
    /// On unless told otherwise.
    public var mergedDone: Bool?
    /// Brings in the issues that are open now, once. Their tasks wait for the person.
    public var backfill: Bool?

    public init(repo: String, connection: String? = nil, labels: [String]? = nil, start: Bool? = nil, close: Bool? = nil, report: Bool? = nil, mergedDone: Bool? = nil, backfill: Bool? = nil) {
        self.repo = repo
        self.connection = connection
        self.labels = labels
        self.start = start
        self.close = close
        self.report = report
        self.mergedDone = mergedDone
        self.backfill = backfill
    }
}

/// `PATCH /api/bots/{bot}/github-repos/{id}`: the fields given change.
public struct EditGithubRepo: Codable, Sendable, Equatable {
    public var connection: String?
    public var labels: [String]?
    public var start: Bool?
    public var close: Bool?
    public var report: Bool?
    public var mergedDone: Bool?
    public var enabled: Bool?

    public init(connection: String? = nil, labels: [String]? = nil, start: Bool? = nil, close: Bool? = nil, report: Bool? = nil, mergedDone: Bool? = nil, enabled: Bool? = nil) {
        self.connection = connection
        self.labels = labels
        self.start = start
        self.close = close
        self.report = report
        self.mergedDone = mergedDone
        self.enabled = enabled
    }
}

/// `POST /api/bots/{bot}/github-repos/{id}/webhook`: what is written into the repository's webhook settings. The secret
/// is given this once; asking again makes a new one.
public struct GithubWebhook: Codable, Sendable, Equatable {
    /// Under the server's own address.
    public var path: String
    public var secret: String

    public init(path: String, secret: String) {
        self.path = path
        self.secret = secret
    }
}

/// `GET /api/bots/{bot}/run-lessons`, for the bot's owner.
public struct RunLessons: Codable, Sendable, Equatable {
    public var every: LessonsEvery
    /// When its work was last gone over (Unix milliseconds), and why that did not come to an end, when it did not.
    public var lookedAt: Int64?
    public var error: String?
    /// Why nothing is gone over for this bot, in the person's language.
    public var whyNot: String?

    public init(every: LessonsEvery, lookedAt: Int64? = nil, error: String? = nil, whyNot: String? = nil) {
        self.every = every
        self.lookedAt = lookedAt
        self.error = error
        self.whyNot = whyNot
    }
}

/// How often a bot's finished work is gone over.
public enum LessonsEvery: Codable, Sendable, Equatable {
    case off
    case daily
    case weekly
    /// A value this app does not know yet.
    case unknown(String)

    public init(from decoder: any Decoder) throws {
        let s = try decoder.singleValueContainer().decode(String.self)
        switch s {
        case "off": self = .off
        case "daily": self = .daily
        case "weekly": self = .weekly
        default: self = .unknown(s)
        }
    }

    public func encode(to encoder: any Encoder) throws {
        var c = encoder.singleValueContainer()
        switch self {
        case .off: try c.encode("off")
        case .daily: try c.encode("daily")
        case .weekly: try c.encode("weekly")
        case .unknown(let s): try c.encode(s)
        }
    }
}

/// `PUT /api/bots/{bot}/run-lessons`.
public struct SetRunLessons: Codable, Sendable, Equatable {
    public var every: LessonsEvery

    public init(every: LessonsEvery) {
        self.every = every
    }
}

/// `POST /api/note-suggestions/{id}/accept`: with `text`, the note is kept in the person's own words.
public struct AcceptNoteSuggestion: Codable, Sendable, Equatable {
    public var text: String?

    public init(text: String? = nil) {
        self.text = text
    }
}

/// `POST /api/bots/{bot}/cases` and `PUT /api/bots/{bot}/cases/{id}`. The files in `evals/` read as this. Saving one the
/// bot proposed says yes to it.
public struct SaveCase: Codable, Sendable, Equatable {
    public var name: String
    public var why: String?
    public var target: CaseTarget?
    public var say: String?
    public var expect: CaseExpect?
    /// For a routine: one of its runs, whose given words are taken as `say`.
    public var run: String?

    public init(name: String, why: String? = nil, target: CaseTarget? = nil, say: String? = nil, expect: CaseExpect? = nil, run: String? = nil) {
        self.name = name
        self.why = why
        self.target = target
        self.say = say
        self.expect = expect
        self.run = run
    }
}

/// `POST /api/bots/{bot}/case-runs`: runs the cases of `target`, or `cases` by id, or all of the bot's.
public struct StartCases: Codable, Sendable, Equatable {
    public var cases: [String]?
    public var target: CaseTarget?
    /// Text to try in place of what is saved: the instructions, the skill's body or the routine's instructions. Needs
    /// `target`, and is not saved.
    public var candidate: String?

    public init(cases: [String]? = nil, target: CaseTarget? = nil, candidate: String? = nil) {
        self.cases = cases
        self.target = target
        self.candidate = candidate
    }
}

/// `POST /api/cards/{id}/answer`.
public struct AnswerCard: Codable, Sendable, Equatable {
    public var values: [CardValue]

    public init(values: [CardValue]) {
        self.values = values
    }
}

/// The body of every failed `/api` request.
public struct ApiError: Codable, Sendable, Equatable {
    public var code: ErrorCode
    public var message: String

    public init(code: ErrorCode, message: String) {
        self.code = code
        self.message = message
    }
}

public enum ErrorCode: Codable, Sendable, Equatable {
    case unauthorized
    case forbidden
    case notFound
    case badRequest
    case `internal`
    case busy
    case conflict
    case codeNeeded
    case codeRefused
    /// A value this app does not know yet.
    case unknown(String)

    public init(from decoder: any Decoder) throws {
        let s = try decoder.singleValueContainer().decode(String.self)
        switch s {
        case "unauthorized": self = .unauthorized
        case "forbidden": self = .forbidden
        case "not_found": self = .notFound
        case "bad_request": self = .badRequest
        case "internal": self = .`internal`
        case "busy": self = .busy
        case "conflict": self = .conflict
        case "code_needed": self = .codeNeeded
        case "code_refused": self = .codeRefused
        default: self = .unknown(s)
        }
    }

    public func encode(to encoder: any Encoder) throws {
        var c = encoder.singleValueContainer()
        switch self {
        case .unauthorized: try c.encode("unauthorized")
        case .forbidden: try c.encode("forbidden")
        case .notFound: try c.encode("not_found")
        case .badRequest: try c.encode("bad_request")
        case .`internal`: try c.encode("internal")
        case .busy: try c.encode("busy")
        case .conflict: try c.encode("conflict")
        case .codeNeeded: try c.encode("code_needed")
        case .codeRefused: try c.encode("code_refused")
        case .unknown(let s): try c.encode(s)
        }
    }
}

/// `POST /api/bots`. The server makes the bot's first chat with it.
public struct CreateBot: Codable, Sendable, Equatable {
    public var name: String
    public var group: String?
    public var avatar: String?
    public var color: String?
    public var description: String?
    public var instructions: String?
    public var model: String?
    public var engine: String?
    /// The bot sets itself up: its first turn starts at once, greets the person and asks what it is for, and it
    /// writes its own description and instructions from the answers. Only for a bot made without instructions.
    public var setUp: Bool?

    public init(name: String, group: String? = nil, avatar: String? = nil, color: String? = nil, description: String? = nil, instructions: String? = nil, model: String? = nil, engine: String? = nil, setUp: Bool? = nil) {
        self.name = name
        self.group = group
        self.avatar = avatar
        self.color = color
        self.description = description
        self.instructions = instructions
        self.model = model
        self.engine = engine
        self.setUp = setUp
    }
}

/// Answer to `CreateBot`.
public struct Created: Codable, Sendable, Equatable {
    public var bot: Bot
    public var chat: Chat

    public init(bot: Bot, chat: Chat) {
        self.bot = bot
        self.chat = chat
    }
}

/// Answer to `DELETE /api/bots/{bot}/chats`: the person's chats with the bot that were deleted, all but the one
/// they talk in and those routines run in.
public struct DeletedChats: Codable, Sendable, Equatable {
    public var chats: [String]

    public init(chats: [String]) {
        self.chats = chats
    }
}

/// `PATCH /api/bots/{bot}`: only the fields given change. An empty string clears `group`, `avatar`, `color`,
/// `description`, `instructions` and `model`.
public struct UpdateBot: Codable, Sendable, Equatable {
    public var name: String?
    public var group: String?
    public var avatar: String?
    public var color: String?
    public var description: String?
    public var instructions: String?
    public var model: String?
    /// `claude`, `codezal` or `codex`; given with `model` when the bot moves to a model the other engine runs. The bot's
    /// chats then start new sessions, since one engine cannot resume the other's.
    public var engine: String?
    /// One of [`EFFORTS`], or empty to leave it to the model.
    public var effort: String?
    public var archived: Bool?
    /// The reviewer, `claude` or empty for none. The owner's alone.
    public var reviewer: String?
    /// Pauses (true) or resumes (false) the bot.
    public var paused: Bool?
    /// Gives the bot a browser (true) or takes it away (false); the owner's alone.
    public var browser: Bool?
    /// Gives the bot a computer (true) or takes it away (false); the owner's alone.
    public var computer: Bool?
    /// The image its computer is made from; empty for the server's default. The owner's alone.
    public var computerImage: String?
    /// The folder the bot works in, as a full path; empty for its own. The owner's alone, and only one who runs or
    /// administers the server sets it.
    public var projectDir: String?
    /// Folders it reads but changes nothing in, as full paths; the whole list, empty for none. The owner's alone.
    public var lockedDirs: [String]?
    /// Whether its agent stays in its folders in its owner's own chats too. The owner's alone.
    public var folderOnly: Bool?
    /// The voice its replies are read aloud in; empty for the device's own. Anyone who may edit the bot.
    public var voice: String?
    /// The address of a document its instructions come from (https); empty to write them on its page again. While
    /// one is given, the instructions are not changed otherwise.
    public var instructionsUrl: String?
    /// `full` (the default), `ask`, `auto` or `plan`: whether a step the agent wants leave for waits for its person's
    /// answer on a card, is first put to the approval model (`auto`), or only the plan is asked about. The owner's
    /// alone.
    public var approval: String?
    /// Replaces the bot's allow rules. The owner's alone.
    public var allowRules: [String]?
    /// Replaces the bot's always-ask rules. The owner's alone.
    public var askRules: [String]?
    /// Replaces the bot's block rules. The owner's alone.
    public var blockRules: [String]?
    /// The account a Claude bot runs on; empty for the server's own sign-in. The owner's alone.
    public var account: String?
    /// Replaces the accounts the bot moves to when its own hits a limit (five at most). The owner's alone.
    public var backupAccounts: [String]?
    /// How much of its account's plan is left, in percent, when the bot moves to a backup account
    /// ([`BACKUP_AT_LEFT_MAX`] at most); 0 to move only at the limit. The owner's alone.
    public var backupAtLeft: Int64?
    /// Moves the bot's browser to another profile: [`SHARED_BROWSER_PROFILE`], [`OWN_BROWSER_PROFILE`] or one of the
    /// owner's profiles by id. Its browser closes, so no page keeps the sign-ins of the profile it left. The owner's
    /// alone.
    public var browserProfile: String?

    public init(name: String? = nil, group: String? = nil, avatar: String? = nil, color: String? = nil, description: String? = nil, instructions: String? = nil, model: String? = nil, engine: String? = nil, effort: String? = nil, archived: Bool? = nil, reviewer: String? = nil, paused: Bool? = nil, browser: Bool? = nil, computer: Bool? = nil, computerImage: String? = nil, projectDir: String? = nil, lockedDirs: [String]? = nil, folderOnly: Bool? = nil, voice: String? = nil, instructionsUrl: String? = nil, approval: String? = nil, allowRules: [String]? = nil, askRules: [String]? = nil, blockRules: [String]? = nil, account: String? = nil, backupAccounts: [String]? = nil, backupAtLeft: Int64? = nil, browserProfile: String? = nil) {
        self.name = name
        self.group = group
        self.avatar = avatar
        self.color = color
        self.description = description
        self.instructions = instructions
        self.model = model
        self.engine = engine
        self.effort = effort
        self.archived = archived
        self.reviewer = reviewer
        self.paused = paused
        self.browser = browser
        self.computer = computer
        self.computerImage = computerImage
        self.projectDir = projectDir
        self.lockedDirs = lockedDirs
        self.folderOnly = folderOnly
        self.voice = voice
        self.instructionsUrl = instructionsUrl
        self.approval = approval
        self.allowRules = allowRules
        self.askRules = askRules
        self.blockRules = blockRules
        self.account = account
        self.backupAccounts = backupAccounts
        self.backupAtLeft = backupAtLeft
        self.browserProfile = browserProfile
    }
}

/// `GET /api/browser`: whether this server can run the browsers bots are given, and which program it would use.
public struct BrowserStatus: Codable, Sendable, Equatable {
    public var available: Bool
    /// The program that would run, when there is one.
    public var binary: String?
    /// Why there is none, in the language asked for.
    public var reason: String?

    public init(available: Bool, binary: String? = nil, reason: String? = nil) {
        self.available = available
        self.binary = binary
        self.reason = reason
    }
}

/// `GET /api/computer`: whether this server can run the computers bots are given, and which Docker it would use.
public struct ComputerStatus: Codable, Sendable, Equatable {
    public var available: Bool
    /// The Docker program that would run, when one was found.
    public var binary: String?
    /// Why computers cannot run, in the language asked for.
    public var reason: String?
    /// The image a computer is made from unless its bot's owner chose another.
    public var defaultImage: String
    /// After how many minutes nobody used it a computer is put to sleep, on the desktop app's own server, where it
    /// can be changed (`PATCH /api/computer`); none on a server elsewhere, where it is fixed.
    public var sleepMinutes: UInt32?

    public init(available: Bool, binary: String? = nil, reason: String? = nil, defaultImage: String, sleepMinutes: UInt32? = nil) {
        self.available = available
        self.binary = binary
        self.reason = reason
        self.defaultImage = defaultImage
        self.sleepMinutes = sleepMinutes
    }
}

/// `GET /api/bots/{bot}/library`.
public struct Library: Codable, Sendable, Equatable {
    public var items: [LibraryItem]
    /// The person's own folders of this library, by name; a folder's parent is another of them.
    public var folders: [LibraryFolder]?
    /// The folder each placed entry is in, by the entry's key; an entry not named is at the top.
    public var placement: [String: String]?

    public init(items: [LibraryItem], folders: [LibraryFolder]? = nil, placement: [String: String]? = nil) {
        self.items = items
        self.folders = folders
        self.placement = placement
    }
}

/// One entry of `GET /api/bots/{bot}/library`.
public struct LibraryItem: Codable, Sendable, Equatable {
    public var kind: LibraryKind
    /// The file's name, or the page's title.
    public var name: String
    /// The bot made it (a picture it took, a page); otherwise the person sent it.
    public var byBot: Bool
    /// The chat it is in; none for a file of the bot's folder outside the folders of chats.
    public var chat: String?
    /// When it was sent or made, in milliseconds since 1970.
    public var at: Int64
    /// A file's id, type and size; for a file of the bot's folder the id is its path there, parts split by `/`.
    public var file: FileInfo?
    /// Where a page opens, a path on the server.
    public var link: String?

    public init(kind: LibraryKind, name: String, byBot: Bool, chat: String? = nil, at: Int64, file: FileInfo? = nil, link: String? = nil) {
        self.kind = kind
        self.name = name
        self.byBot = byBot
        self.chat = chat
        self.at = at
        self.file = file
        self.link = link
    }
}

/// What an entry of the library is.
public enum LibraryKind: Codable, Sendable, Equatable {
    case file
    case page
    case folder
    /// A value this app does not know yet.
    case unknown(String)

    public init(from decoder: any Decoder) throws {
        let s = try decoder.singleValueContainer().decode(String.self)
        switch s {
        case "file": self = .file
        case "page": self = .page
        case "folder": self = .folder
        default: self = .unknown(s)
        }
    }

    public func encode(to encoder: any Encoder) throws {
        var c = encoder.singleValueContainer()
        switch self {
        case .file: try c.encode("file")
        case .page: try c.encode("page")
        case .folder: try c.encode("folder")
        case .unknown(let s): try c.encode(s)
        }
    }
}

/// A folder a person sorts a bot's library into.
public struct LibraryFolder: Codable, Sendable, Equatable {
    public var id: String
    public var name: String
    public var parent: String?

    public init(id: String, name: String, parent: String? = nil) {
        self.id = id
        self.name = name
        self.parent = parent
    }
}

public struct LibraryFolderChangeCreate: Codable, Sendable, Equatable {
    public var name: String
    public var parent: String?
    public var items: [String]?

    public init(name: String, parent: String? = nil, items: [String]? = nil) {
        self.name = name
        self.parent = parent
        self.items = items
    }
}

public struct LibraryFolderChangeRename: Codable, Sendable, Equatable {
    public var folder: String
    public var name: String

    public init(folder: String, name: String) {
        self.folder = folder
        self.name = name
    }
}

public struct LibraryFolderChangeDelete: Codable, Sendable, Equatable {
    public var folder: String

    public init(folder: String) {
        self.folder = folder
    }
}

public struct LibraryFolderChangeMove: Codable, Sendable, Equatable {
    public var folder: String
    public var parent: String?

    public init(folder: String, parent: String? = nil) {
        self.folder = folder
        self.parent = parent
    }
}

public struct LibraryFolderChangePlace: Codable, Sendable, Equatable {
    public var items: [String]
    public var folder: String?

    public init(items: [String], folder: String? = nil) {
        self.items = items
        self.folder = folder
    }
}

/// `POST /api/bots/{bot}/library/folders`: one change to the person's folders; the answer is the library again.
public enum LibraryFolderChange: Codable, Sendable, Equatable {
    /// A new folder, in `parent` or at the top, with `items` (entry keys) moved into it.
    case create(LibraryFolderChangeCreate)
    case rename(LibraryFolderChangeRename)
    /// The folder and the folders in it go; their entries go back to the top.
    case delete(LibraryFolderChangeDelete)
    /// The folder goes into `parent`, or to the top.
    case move(LibraryFolderChangeMove)
    /// The entries go into `folder`, or back to the top.
    case place(LibraryFolderChangePlace)
    /// A `type` this app does not know yet.
    case unknown(String)

    private enum TagKey: String, CodingKey { case tag = "type" }

    public init(from decoder: any Decoder) throws {
        let tag = try decoder.container(keyedBy: TagKey.self).decode(String.self, forKey: .tag)
        switch tag {
        case "create": self = .create(try LibraryFolderChangeCreate(from: decoder))
        case "rename": self = .rename(try LibraryFolderChangeRename(from: decoder))
        case "delete": self = .delete(try LibraryFolderChangeDelete(from: decoder))
        case "move": self = .move(try LibraryFolderChangeMove(from: decoder))
        case "place": self = .place(try LibraryFolderChangePlace(from: decoder))
        default: self = .unknown(tag)
        }
    }

    public func encode(to encoder: any Encoder) throws {
        var c = encoder.container(keyedBy: TagKey.self)
        switch self {
        case .create(let v): try c.encode("create", forKey: .tag); try v.encode(to: encoder)
        case .rename(let v): try c.encode("rename", forKey: .tag); try v.encode(to: encoder)
        case .delete(let v): try c.encode("delete", forKey: .tag); try v.encode(to: encoder)
        case .move(let v): try c.encode("move", forKey: .tag); try v.encode(to: encoder)
        case .place(let v): try c.encode("place", forKey: .tag); try v.encode(to: encoder)
        case .unknown(let t): try c.encode(t, forKey: .tag)
        }
    }
}

/// `POST /api/bots/{bot}/computer/control`: the viewer takes the mouse and keyboard, or gives them back. A viewer
/// takes them only while its screen is open, and gives them back when it closes.
public struct ComputerControl: Codable, Sendable, Equatable {
    public var viewer: String
    public var on: Bool

    public init(viewer: String, on: Bool) {
        self.viewer = viewer
        self.on = on
    }
}

/// `POST /api/groups` and `PATCH /api/groups/{group}`. A `kind` on a new group makes a team space, which only the
/// owner and the admins make and change; a `kind` on one's own folder turns it into a space, its bots with it.
public struct EditGroup: Codable, Sendable, Equatable {
    public var name: String?
    public var position: Int64?
    public var kind: SpaceKind?
    public var membersEdit: Bool?

    public init(name: String? = nil, position: Int64? = nil, kind: SpaceKind? = nil, membersEdit: Bool? = nil) {
        self.name = name
        self.position = position
        self.kind = kind
        self.membersEdit = membersEdit
    }
}

/// `PUT /api/groups/{group}/members` (the owner or an admin): who is in the space from now on. A person left out
/// is out, and so loses the space's bots; their chats with them stay theirs to read.
public struct SetSpaceMembers: Codable, Sendable, Equatable {
    public var people: [String]

    public init(people: [String]) {
        self.people = people
    }
}

/// The answer of `POST /api/groups/{group}/join`.
public struct Joined: Codable, Sendable, Equatable {
    public var state: JoinState

    public init(state: JoinState) {
        self.state = state
    }
}

/// What `POST /api/groups/{group}/join` did.
public enum JoinState: Codable, Sendable, Equatable {
    case joined
    case requested
    /// A value this app does not know yet.
    case unknown(String)

    public init(from decoder: any Decoder) throws {
        let s = try decoder.singleValueContainer().decode(String.self)
        switch s {
        case "joined": self = .joined
        case "requested": self = .requested
        default: self = .unknown(s)
        }
    }

    public func encode(to encoder: any Encoder) throws {
        var c = encoder.singleValueContainer()
        switch self {
        case .joined: try c.encode("joined")
        case .requested: try c.encode("requested")
        case .unknown(let s): try c.encode(s)
        }
    }
}

/// `POST /api/groups/{group}/requests/{person}` (the owner or an admin): let the person in, or turn the request
/// down. Either way the request is gone.
public struct AnswerSpaceRequest: Codable, Sendable, Equatable {
    public var allow: Bool

    public init(allow: Bool) {
        self.allow = allow
    }
}

/// `PUT /api/places`: the places to keep for the person; bots not named keep theirs.
public struct SetPlaces: Codable, Sendable, Equatable {
    public var places: [BotPlace]

    public init(places: [BotPlace]) {
        self.places = places
    }
}

/// `POST /api/bots/{bot}/chats` and `PATCH /api/chats/{chat}`. A new chat takes only `title`; a change sets what it
/// names and leaves the rest. Only `title` applies to a group chat.
public struct EditChat: Codable, Sendable, Equatable {
    public var title: String?
    /// One emoji; empty takes the icon away.
    public var icon: String?
    public var onTop: Bool?
    public var archived: Bool?
    /// Puts the chat out of the list until this time, in milliseconds since the epoch; 0 brings it back now.
    public var snoozedUntil: Int64?

    public init(title: String? = nil, icon: String? = nil, onTop: Bool? = nil, archived: Bool? = nil, snoozedUntil: Int64? = nil) {
        self.title = title
        self.icon = icon
        self.onTop = onTop
        self.archived = archived
        self.snoozedUntil = snoozedUntil
    }
}

/// A model provider the person can give a key for, in `GET /api/providers`. The key itself is never sent back.
public struct Provider: Codable, Sendable, Equatable {
    /// What a bot's model starts with: `openrouter` in `openrouter/moonshotai/kimi-k2`.
    public var id: String
    public var name: String
    /// Whether a key is set (for `custom`: whether the endpoint is set).
    public var set: Bool
    /// The endpoint of the person's own provider.
    public var baseUrl: String?

    public init(id: String, name: String, set: Bool, baseUrl: String? = nil) {
        self.id = id
        self.name = name
        self.set = set
        self.baseUrl = baseUrl
    }
}

/// `PUT /api/providers/{provider}`.
public struct SetProvider: Codable, Sendable, Equatable {
    /// The API key; required except for `custom`, where an endpoint may need none.
    public var key: String?
    /// Required for `custom`, an `http` or `https` address of an OpenAI-compatible API (`…/v1`).
    public var baseUrl: String?

    public init(key: String? = nil, baseUrl: String? = nil) {
        self.key = key
        self.baseUrl = baseUrl
    }
}

/// The models of Claude or of one provider. `error` says why the list is short or empty: no key, a key the
/// provider refused, a provider that lists none; a model it does not list can still be written by hand.
public struct ModelList: Codable, Sendable, Equatable {
    public var models: [ModelChoice]
    public var error: String?

    public init(models: [ModelChoice], error: String? = nil) {
        self.models = models
        self.error = error
    }
}

/// A model a bot can be given, in `GET /api/models/claude`, `GET /api/models/codex`, `GET /api/models/{agent}` and `GET /api/providers/{provider}/models`.
public struct ModelChoice: Codable, Sendable, Equatable {
    /// What the bot's model is set to: `opus` for Claude, the provider's own id (`moonshotai/kimi-k2`) for a
    /// provider, whose bots name it as `provider/id`.
    public var id: String
    public var name: String
    /// The efforts the model takes, from [`EFFORTS`]; empty when it takes none. Not given when unknown, and then
    /// every effort is offered.
    public var efforts: [String]?
    /// For the default, whose `id` is empty: the model it stands for now, as the engine names it ("Opus 5.5"). Not
    /// given when the engine does not say.
    public var standsFor: String?

    public init(id: String, name: String, efforts: [String]? = nil, standsFor: String? = nil) {
        self.id = id
        self.name = name
        self.efforts = efforts
        self.standsFor = standsFor
    }
}

/// One of the other coding agents a server can run (OpenCode, Gemini CLI, …), in `GET /api/agents`. The `id` is the
/// engine's name; its models are at `GET /api/models/{id}`.
public struct AgentInfo: Codable, Sendable, Equatable {
    public var id: String
    public var name: String
    /// Whether the agent is on the server. The server installs OpenCode and Antigravity, the others are installed by hand.
    public var installed: Bool

    public init(id: String, name: String, installed: Bool) {
        self.id = id
        self.name = name
        self.installed = installed
    }
}

/// A note a bot keeps. With `bot` it is about that bot's work; without, about the person, for all their bots.
public struct Note: Codable, Sendable, Equatable {
    public var id: String
    public var bot: String?
    public var text: String
    /// Always given to the agent, within a byte budget; otherwise the agent finds it by searching.
    public var essential: Bool
    /// Who wrote it last: `person` or `bot`.
    public var origin: String
    /// Unix milliseconds.
    public var updatedAt: Int64
    /// From this time (Unix milliseconds) the note is no longer given to the agent or found by search, but it stays
    /// here until the person forgets it.
    public var expiresAt: Int64?
    /// The message the bot learned it from, when a bot wrote it in a chat that is still there. The person can open
    /// the chat there to see what was said.
    public var source: NoteSource?

    public init(id: String, bot: String? = nil, text: String, essential: Bool, origin: String, updatedAt: Int64, expiresAt: Int64? = nil, source: NoteSource? = nil) {
        self.id = id
        self.bot = bot
        self.text = text
        self.essential = essential
        self.origin = origin
        self.updatedAt = updatedAt
        self.expiresAt = expiresAt
        self.source = source
    }
}

/// Where a note was learned: a message in one of the person's chats.
public struct NoteSource: Codable, Sendable, Equatable {
    public var chat: String
    public var message: String
    /// When the message was written (Unix ms).
    public var at: Int64

    public init(chat: String, message: String, at: Int64) {
        self.chat = chat
        self.message = message
        self.at = at
    }
}

/// `GET /api/notes` (the person's own) and `GET /api/bots/{bot}/notes`.
public struct Notes: Codable, Sendable, Equatable {
    public var notes: [Note]
    /// Bytes the notes that are always given take, and how many they may take.
    public var essentialBytes: UInt64
    public var essentialBudget: UInt64

    public init(notes: [Note], essentialBytes: UInt64, essentialBudget: UInt64) {
        self.notes = notes
        self.essentialBytes = essentialBytes
        self.essentialBudget = essentialBudget
    }
}

/// `POST /api/notes` (about the person) and `POST /api/bots/{bot}/notes`.
public struct NewNote: Codable, Sendable, Equatable {
    public var text: String
    public var essential: Bool?

    public init(text: String, essential: Bool? = nil) {
        self.text = text
        self.essential = essential
    }
}

/// `PATCH /api/notes/{note}`.
public struct EditNote: Codable, Sendable, Equatable {
    public var text: String?
    public var essential: Bool?

    public init(text: String? = nil, essential: Bool? = nil) {
        self.text = text
        self.essential = essential
    }
}

public struct NoteHistory: Codable, Sendable, Equatable {
    public var changes: [NoteChange]

    public init(changes: [NoteChange]) {
        self.changes = changes
    }
}

/// What a link leads to, read by the server from the page's head when the person asks (`GET /api/link-preview?url=`):
/// the page's own words about itself, plain text. Any part may be missing.
public struct LinkPreview: Codable, Sendable, Equatable {
    /// The address read, after any redirect it was sent on by.
    public var url: String
    public var title: String?
    public var description: String?
    /// The site's name, as it gives it, or else its host.
    public var site: String

    public init(url: String, title: String? = nil, description: String? = nil, site: String) {
        self.url = url
        self.title = title
        self.description = description
        self.site = site
    }
}

/// The message the person is likely to send next (`POST /api/chats/{chat}/next`); none when no next one is clear.
public struct NextMessage: Codable, Sendable, Equatable {
    public var text: String?

    public init(text: String? = nil) {
        self.text = text
    }
}

/// A key a person made to ask their bots from a script (`POST /api/ask/{bot}`), as `GET /api/ask-keys` lists it. The
/// key itself is shown once, when it is made.
public struct AskKey: Codable, Sendable, Equatable {
    public var id: String
    /// What the person called it: the script or machine it is for.
    public var name: String
    /// Unix milliseconds.
    public var createdAt: Int64
    public var lastUsedAt: Int64?
    /// What it opens; from a server that knows no scopes empty, which is asking alone.
    public var scopes: [KeyScope]?

    public init(id: String, name: String, createdAt: Int64, lastUsedAt: Int64? = nil, scopes: [KeyScope]? = nil) {
        self.id = id
        self.name = name
        self.createdAt = createdAt
        self.lastUsedAt = lastUsedAt
        self.scopes = scopes
    }
}

/// What a key opens at the server's MCP address for other programs (`/api/ask-mcp`). Each opens only what it says; the
/// list of bots comes with any of them.
public enum KeyScope: Codable, Sendable, Equatable {
    case ask
    case read
    case tasks
    case routines
    /// A value this app does not know yet.
    case unknown(String)

    public init(from decoder: any Decoder) throws {
        let s = try decoder.singleValueContainer().decode(String.self)
        switch s {
        case "ask": self = .ask
        case "read": self = .read
        case "tasks": self = .tasks
        case "routines": self = .routines
        default: self = .unknown(s)
        }
    }

    public func encode(to encoder: any Encoder) throws {
        var c = encoder.singleValueContainer()
        switch self {
        case .ask: try c.encode("ask")
        case .read: try c.encode("read")
        case .tasks: try c.encode("tasks")
        case .routines: try c.encode("routines")
        case .unknown(let s): try c.encode(s)
        }
    }
}

/// `POST /api/ask-keys`.
public struct NewAskKey: Codable, Sendable, Equatable {
    public var name: String
    /// What it opens; asking alone when none is given.
    public var scopes: [KeyScope]?

    public init(name: String, scopes: [KeyScope]? = nil) {
        self.name = name
        self.scopes = scopes
    }
}

/// A key just made: the only time its secret is given.
public struct MadeAskKey: Codable, Sendable, Equatable {
    public var key: AskKey
    /// What a script sends as `Authorization: Bearer`.
    public var secret: String

    public init(key: AskKey, secret: String) {
        self.key = key
        self.secret = secret
    }
}

/// `GET /api/ask-keys/{id}/calls`: the latest calls made with a key, newest first.
public struct AskKeyCalls: Codable, Sendable, Equatable {
    public var calls: [AskKeyCall]

    public init(calls: [AskKeyCall]) {
        self.calls = calls
    }
}

/// One call made with a key: never the words sent or given back.
public struct AskKeyCall: Codable, Sendable, Equatable {
    public var tool: String
    /// The id of the bot, task, routine, run or chat it was about.
    public var target: String?
    /// `ok`, `error` when it could not be done, `refused` when the key does not open it.
    public var outcome: String
    /// Unix milliseconds.
    public var at: Int64

    public init(tool: String, target: String? = nil, outcome: String, at: Int64) {
        self.tool = tool
        self.target = target
        self.outcome = outcome
        self.at = at
    }
}

/// `POST /api/ask/{bot}`: words for the bot, from a script.
public struct Ask: Codable, Sendable, Equatable {
    public var text: String
    /// How long to wait for the answer, in seconds; 120 when left out, 600 at most. A longer answer is still given in
    /// the chat.
    public var wait: UInt32?
    /// Sending the same one again (a retry) starts no second turn.
    public var nonce: String?

    public init(text: String, wait: UInt32? = nil, nonce: String? = nil) {
        self.text = text
        self.wait = wait
        self.nonce = nonce
    }
}

/// What an ask came to: the bot's answer once it gave it, or only where to find it when the wait ended first.
public struct Asked: Codable, Sendable, Equatable {
    /// The chat the words went to: the person's main chat with the bot.
    public var chat: String
    /// The person's message there.
    public var message: String
    /// Whether the bot's turn ended within the wait.
    public var done: Bool
    /// How the turn ended, once it did.
    public var status: MessageStatus?
    /// The bot's words, once its turn ended.
    public var answer: String?

    public init(chat: String, message: String, done: Bool, status: MessageStatus? = nil, answer: String? = nil) {
        self.chat = chat
        self.message = message
        self.done = done
        self.status = status
        self.answer = answer
    }
}

/// `GET /api/doctor`, for a manager: the server's check of its own data.
public struct DoctorReport: Codable, Sendable, Equatable {
    public var checks: [DoctorCheck]
    /// Where a repair moved the folders left behind, in the data folder.
    public var movedTo: String?

    public init(checks: [DoctorCheck], movedTo: String? = nil) {
        self.checks = checks
        self.movedTo = movedTo
    }
}

/// One check of `GET /api/doctor`: `stuck_turns`, `stale_cards`, `stray_folders`, `database` or `disk`.
public struct DoctorCheck: Codable, Sendable, Equatable {
    public var id: String
    public var status: DoctorStatus
    /// How many were found.
    public var count: UInt64
    /// For the folders, their size; for the disk, its free space.
    public var bytes: UInt64?
    /// Whether `POST /api/doctor/repair` can mend what was found.
    public var repairable: Bool

    public init(id: String, status: DoctorStatus, count: UInt64, bytes: UInt64? = nil, repairable: Bool) {
        self.id = id
        self.status = status
        self.count = count
        self.bytes = bytes
        self.repairable = repairable
    }
}

/// How a check of the server's own data came out.
public enum DoctorStatus: Codable, Sendable, Equatable {
    case ok
    case warn
    case bad
    /// A value this app does not know yet.
    case unknown(String)

    public init(from decoder: any Decoder) throws {
        let s = try decoder.singleValueContainer().decode(String.self)
        switch s {
        case "ok": self = .ok
        case "warn": self = .warn
        case "bad": self = .bad
        default: self = .unknown(s)
        }
    }

    public func encode(to encoder: any Encoder) throws {
        var c = encoder.singleValueContainer()
        switch self {
        case .ok: try c.encode("ok")
        case .warn: try c.encode("warn")
        case .bad: try c.encode("bad")
        case .unknown(let s): try c.encode(s)
        }
    }
}

/// `GET /api/problems`, for the owner: the worst first, then the latest.
public struct Problems: Codable, Sendable, Equatable {
    public var problems: [Problem]
    /// Whether the owner's phones are told of new ones.
    public var tells: Bool
    /// Whether one can be sent to those who make OpenRustBot (`POST /api/problems/report`).
    public var reports: Bool?

    public init(problems: [Problem], tells: Bool, reports: Bool? = nil) {
        self.problems = problems
        self.tells = tells
        self.reports = reports
    }
}

/// One kind of problem: all that say the same from the same part of the server.
public struct Problem: Codable, Sendable, Equatable {
    public var id: Int64
    public var level: ProblemLevel
    /// The part of the server it comes from, as its code names it.
    public var source: String
    /// What the kind says, without what differs from one time to the next.
    public var kind: String
    /// The last of them as it was written, with what looks like a secret hidden.
    public var sample: String
    /// The version, of the server or the app it is from, when it last came.
    public var version: String
    public var count: Int64
    /// In milliseconds since 1970.
    public var firstAt: Int64
    public var lastAt: Int64
    /// It comes from a library the server uses, not from the server's own code: the owner is never told of it.
    public var outside: Bool?
    /// The owner is not told of it.
    public var muted: Bool?
    public var app: ProblemApp?

    public init(id: Int64, level: ProblemLevel, source: String, kind: String, sample: String, version: String, count: Int64, firstAt: Int64, lastAt: Int64, outside: Bool? = nil, muted: Bool? = nil, app: ProblemApp? = nil) {
        self.id = id
        self.level = level
        self.source = source
        self.kind = kind
        self.sample = sample
        self.version = version
        self.count = count
        self.firstAt = firstAt
        self.lastAt = lastAt
        self.outside = outside
        self.muted = muted
        self.app = app
    }
}

/// How bad a problem is.
public enum ProblemLevel: Codable, Sendable, Equatable {
    case crash
    case error
    case warning
    /// A value this app does not know yet.
    case unknown(String)

    public init(from decoder: any Decoder) throws {
        let s = try decoder.singleValueContainer().decode(String.self)
        switch s {
        case "crash": self = .crash
        case "error": self = .error
        case "warning": self = .warning
        default: self = .unknown(s)
        }
    }

    public func encode(to encoder: any Encoder) throws {
        var c = encoder.singleValueContainer()
        switch self {
        case .crash: try c.encode("crash")
        case .error: try c.encode("error")
        case .warning: try c.encode("warning")
        case .unknown(let s): try c.encode(s)
        }
    }
}

/// Whose a problem is.
public enum ProblemApp: Codable, Sendable, Equatable {
    case desktop
    case phone
    case server
    /// A value this app does not know yet.
    case unknown(String)

    public init(from decoder: any Decoder) throws {
        let s = try decoder.singleValueContainer().decode(String.self)
        switch s {
        case "desktop": self = .desktop
        case "phone": self = .phone
        case "server": self = .server
        default: self = .unknown(s)
        }
    }

    public func encode(to encoder: any Encoder) throws {
        var c = encoder.singleValueContainer()
        switch self {
        case .desktop: try c.encode("desktop")
        case .phone: try c.encode("phone")
        case .server: try c.encode("server")
        case .unknown(let s): try c.encode(s)
        }
    }
}

/// `PUT /api/problems/{id}/muted` and `PUT /api/problems/tells`.
public struct ProblemSwitch: Codable, Sendable, Equatable {
    public var on: Bool

    public init(on: Bool) {
        self.on = on
    }
}

/// `POST /api/problems/crashes`: an app's crashes since it last sent them, from anyone signed in. An app that got no
/// answer sends them again, and the server counts each once.
public struct AppCrashes: Codable, Sendable, Equatable {
    public var app: ProblemApp
    public var crashes: [AppCrash]

    public init(app: ProblemApp, crashes: [AppCrash]) {
        self.app = app
        self.crashes = crashes
    }
}

public struct AppCrash: Codable, Sendable, Equatable {
    /// In milliseconds since 1970.
    public var at: Int64
    /// Where in the app's code it stopped.
    public var place: String
    public var words: String
    /// The app's version when it crashed.
    public var version: String
    /// The device's system, such as `iOS 27.1, iPhone17,1`.
    public var system: String?

    public init(at: Int64, place: String, words: String, version: String, system: String? = nil) {
        self.at = at
        self.place = place
        self.words = words
        self.version = version
        self.system = system
    }
}

/// `POST /api/problems/report`, for the owner: the words they read and agreed to send, unchanged.
public struct ProblemReport: Codable, Sendable, Equatable {
    public var text: String

    public init(text: String) {
        self.text = text
    }
}

/// `GET /api/messages/{message}/report`, for the owner: a failed answer in the words a report of it would go in.
public struct TurnReport: Codable, Sendable, Equatable {
    public var text: String
    /// Whether it can be sent (`POST /api/problems/report`), or only read and copied.
    public var sends: Bool

    public init(text: String, sends: Bool) {
        self.text = text
        self.sends = sends
    }
}

/// `POST /api/doctor/repair`: the checks to repair, by id.
public struct DoctorRepair: Codable, Sendable, Equatable {
    public var checks: [String]

    public init(checks: [String]) {
        self.checks = checks
    }
}

/// `GET`/`PUT /api/rules`: rules a person writes once for all the bots they own, read before each bot's own lists
/// and written the same way.
public struct PersonRules: Codable, Sendable, Equatable {
    public var allow: [String]?
    public var ask: [String]?
    public var block: [String]?

    public init(allow: [String]? = nil, ask: [String]? = nil, block: [String]? = nil) {
        self.allow = allow
        self.ask = ask
        self.block = block
    }
}

public struct MemoryFlags: Codable, Sendable, Equatable {
    public var flags: [MemoryFlag]

    public init(flags: [MemoryFlag]) {
        self.flags = flags
    }
}

/// `POST /api/memory-flags/{id}/answer`: the right information, which becomes a note.
public struct AnswerMemoryFlag: Codable, Sendable, Equatable {
    public var text: String

    public init(text: String) {
        self.text = text
    }
}

public struct Promises: Codable, Sendable, Equatable {
    public var promises: [Promise]

    public init(promises: [Promise]) {
        self.promises = promises
    }
}

/// A promise the person made to someone else, kept by a bot (`GET /api/promises`, and on Today).
public struct Promise: Codable, Sendable, Equatable {
    public var id: String
    public var bot: String
    /// The chat it was kept from.
    public var chat: String?
    public var what: String
    public var to: String
    /// The day it is due, YYYY-MM-DD.
    public var due: String?
    public var createdAt: Int64

    public init(id: String, bot: String, chat: String? = nil, what: String, to: String, due: String? = nil, createdAt: Int64) {
        self.id = id
        self.bot = bot
        self.chat = chat
        self.what = what
        self.to = to
        self.due = due
        self.createdAt = createdAt
    }
}

/// `GET /api/routines/upcoming?days=…`: when the person's routines will run in the days ahead, the soonest first, as
/// their schedules say now (a routine that waits for a page or a mail may skip a time).
public struct UpcomingRuns: Codable, Sendable, Equatable {
    public var runs: [UpcomingRun]?
    /// The routines that run more often than the list shows; only their first times are in it.
    public var more: [String]?

    public init(runs: [UpcomingRun]? = nil, more: [String]? = nil) {
        self.runs = runs
        self.more = more
    }
}

public struct UpcomingRun: Codable, Sendable, Equatable {
    public var routine: String
    public var name: String
    public var bot: String
    /// Unix milliseconds.
    public var at: Int64

    public init(routine: String, name: String, bot: String, at: Int64) {
        self.routine = routine
        self.name = name
        self.bot = bot
        self.at = at
    }
}

/// `GET /api/memory` and `PATCH /api/memory`: how the person's bots keep notes, for the person alone.
public struct MemorySettings: Codable, Sendable, Equatable {
    /// `provider/model` of the embeddings model that lets search find notes by meaning; empty is off. The text of the
    /// notes is sent to that provider, with the person's key for it.
    public var embeddings: String
    /// A bot goes over a chat and updates its notes after this many of the person's turns: 0 (never), 10, 20 or 40.
    public var reviewEvery: UInt32
    /// A minute after one of the person's chats goes quiet, a small model notes what they still have to see to (a
    /// deadline, a reply they owe, a next step, an idea) for Today, within a few looks a day for each person.
    public var looseEnds: Bool?
    /// The person's assistant goes over their chats and connected apps three times a working day, prepares what it can
    /// and keeps what waits for them on Today. Kept as a routine of theirs, which this switches on and off.
    public var workFinder: Bool?
    /// The hours the person is reminded in on their own clock, 0 to 23: from the first, until the last begins. None from
    /// a server that keeps none.
    public var remindFrom: Int64?
    public var remindUntil: Int64?
    /// How much the person's bots start by themselves. None from a server that keeps none.
    public var proactivity: Proactivity?
    /// The turns they may start by themselves in a day, and what these may cost; none is no limit of its own.
    public var proactiveTurns: UInt32?
    public var proactiveUsd: Double?
    /// Paused until then, Unix milliseconds.
    public var proactivePausedUntil: Int64?

    public init(embeddings: String, reviewEvery: UInt32, looseEnds: Bool? = nil, workFinder: Bool? = nil, remindFrom: Int64? = nil, remindUntil: Int64? = nil, proactivity: Proactivity? = nil, proactiveTurns: UInt32? = nil, proactiveUsd: Double? = nil, proactivePausedUntil: Int64? = nil) {
        self.embeddings = embeddings
        self.reviewEvery = reviewEvery
        self.looseEnds = looseEnds
        self.workFinder = workFinder
        self.remindFrom = remindFrom
        self.remindUntil = remindUntil
        self.proactivity = proactivity
        self.proactiveTurns = proactiveTurns
        self.proactiveUsd = proactiveUsd
        self.proactivePausedUntil = proactivePausedUntil
    }
}

/// How much a person's bots start by themselves. What the person asked for (a message, a routine of theirs, a reminder
/// they wanted) comes at every level.
public enum Proactivity: Codable, Sendable, Equatable {
    case off
    case remind
    case assist
    /// A value this app does not know yet.
    case unknown(String)

    public init(from decoder: any Decoder) throws {
        let s = try decoder.singleValueContainer().decode(String.self)
        switch s {
        case "off": self = .off
        case "remind": self = .remind
        case "assist": self = .assist
        default: self = .unknown(s)
        }
    }

    public func encode(to encoder: any Encoder) throws {
        var c = encoder.singleValueContainer()
        switch self {
        case .off: try c.encode("off")
        case .remind: try c.encode("remind")
        case .assist: try c.encode("assist")
        case .unknown(let s): try c.encode(s)
        }
    }
}

/// `GET /api/profile` and `PUT /api/profile`: the person's own profile.
public struct MyProfile: Codable, Sendable, Equatable {
    public var name: String
    /// The address their account knows them by, when they came in through one.
    public var email: String?
    public var profile: Profile?
    /// Whether they have a picture (`GET /api/profile/photo`).
    public var hasPhoto: Bool?

    public init(name: String, email: String? = nil, profile: Profile? = nil, hasPhoto: Bool? = nil) {
        self.name = name
        self.email = email
        self.profile = profile
        self.hasPhoto = hasPhoto
    }
}

/// What a person tells their bots about themselves. The bots read it in the person's own chats with them, never in a
/// group chat, where the others would read it through the bot.
public struct Profile: Codable, Sendable, Equatable {
    /// How the bots address the person, such as their first name.
    public var addressAs: String?
    /// What the person does.
    public var occupation: String?
    /// Whether they use their bots mostly for work, for their own things, or both.
    public var focus: ProfileFocus?
    /// Kinds of work they want help with: `research`, `writing`, `documents`, `web`, `planning`, `code`, `learning`.
    public var helpWith: [String]?
    /// What they wrote about themselves for every bot to read.
    public var about: String?

    public init(addressAs: String? = nil, occupation: String? = nil, focus: ProfileFocus? = nil, helpWith: [String]? = nil, about: String? = nil) {
        self.addressAs = addressAs
        self.occupation = occupation
        self.focus = focus
        self.helpWith = helpWith
        self.about = about
    }
}

/// What a person uses their bots for, mostly.
public enum ProfileFocus: Codable, Sendable, Equatable {
    case work
    case personal
    case both
    /// A value this app does not know yet.
    case unknown(String)

    public init(from decoder: any Decoder) throws {
        let s = try decoder.singleValueContainer().decode(String.self)
        switch s {
        case "work": self = .work
        case "personal": self = .personal
        case "both": self = .both
        default: self = .unknown(s)
        }
    }

    public func encode(to encoder: any Encoder) throws {
        var c = encoder.singleValueContainer()
        switch self {
        case .work: try c.encode("work")
        case .personal: try c.encode("personal")
        case .both: try c.encode("both")
        case .unknown(let s): try c.encode(s)
        }
    }
}

/// `PUT /api/profile`: the person's name and profile, whole.
public struct EditProfile: Codable, Sendable, Equatable {
    public var name: String
    public var profile: Profile?

    public init(name: String, profile: Profile? = nil) {
        self.name = name
        self.profile = profile
    }
}

/// `GET /api/profile/photo` and `PUT /api/profile/photo`: the person's picture as a `data:image/...;base64,` URL;
/// none when they have none, or to take it away.
public struct ProfilePhoto: Codable, Sendable, Equatable {
    public var photo: String?

    public init(photo: String? = nil) {
        self.photo = photo
    }
}

/// A bot's own picture as a `data:image/png;base64,` URL. `PUT /api/bots/{bot}/picture` gives the bot one, which the
/// server keeps as a 256-pixel square and names in the bot's avatar as `picture:<hash>`; `GET
/// /api/bot-pictures/{hash}` reads it back; `POST /api/bot-pictures/draw` answers with one drawn from a description,
/// not yet given to any bot.
public struct BotPicture: Codable, Sendable, Equatable {
    public var picture: String?

    public init(picture: String? = nil) {
        self.picture = picture
    }
}

/// `POST /api/bot-pictures/draw`: what the picture shows, in the person's words. It is drawn with their own key for a
/// provider that makes pictures.
public struct DrawBotPicture: Codable, Sendable, Equatable {
    public var description: String

    public init(description: String) {
        self.description = description
    }
}

/// `PATCH /api/memory`: only what is given changes.
public struct EditMemorySettings: Codable, Sendable, Equatable {
    public var embeddings: String?
    public var reviewEvery: UInt32?
    public var looseEnds: Bool?
    public var workFinder: Bool?
    /// The first hour the person is reminded in, before `remind_until`.
    public var remindFrom: Int64?
    public var remindUntil: Int64?
    /// The time zone the person is in, for the times of the routine `work_finder` makes and for their reminders; the
    /// server's without one.
    public var timezone: String?
    /// `Assist` switches the looks over the person's work on and the others switch them off, as `work_finder` does.
    public var proactivity: Proactivity?
    /// One of `PROACTIVE_TURNS`.
    public var proactiveTurns: UInt32?
    /// 0 for no limit.
    public var proactiveUsd: Double?
    /// Paused until the person's next morning, or no longer.
    public var proactivePaused: Bool?

    public init(embeddings: String? = nil, reviewEvery: UInt32? = nil, looseEnds: Bool? = nil, workFinder: Bool? = nil, remindFrom: Int64? = nil, remindUntil: Int64? = nil, timezone: String? = nil, proactivity: Proactivity? = nil, proactiveTurns: UInt32? = nil, proactiveUsd: Double? = nil, proactivePaused: Bool? = nil) {
        self.embeddings = embeddings
        self.reviewEvery = reviewEvery
        self.looseEnds = looseEnds
        self.workFinder = workFinder
        self.remindFrom = remindFrom
        self.remindUntil = remindUntil
        self.timezone = timezone
        self.proactivity = proactivity
        self.proactiveTurns = proactiveTurns
        self.proactiveUsd = proactiveUsd
        self.proactivePaused = proactivePaused
    }
}

/// `GET /api/voice` and `PATCH /api/voice`: how the person's voice is turned into words, for the person alone.
public struct VoiceSettings: Codable, Sendable, Equatable {
    /// `provider/model` of the speech-to-text model; empty is off. The recording is sent to that provider, with the
    /// person's key for it.
    public var transcription: String
    /// `provider/model` of the text-to-speech model that reads replies aloud; empty leaves that to the device's own
    /// voice. The words read are sent to that provider, with the person's key for it.
    public var speech: String?
    /// The voice that model speaks in (`alloy`, `tr-TR-Chirp3-HD-Kore`); empty is the provider's own.
    public var speechVoice: String?
    /// The language recordings are written out in, two letters (`tr`); empty is the language the app shows.
    public var dictationLanguage: String?
    /// `provider/model` of the live voice that calls speak with (`gemini/gemini-4-live`, `openai/gpt-live-1.1`);
    /// empty turns calls off. A call's audio and the bot's answers go to that provider, with the person's key for it.
    public var live: String?
    /// The voice the live model speaks in (`Kore`, `marin`); empty is the provider's own.
    public var liveVoice: String?

    public init(transcription: String, speech: String? = nil, speechVoice: String? = nil, dictationLanguage: String? = nil, live: String? = nil, liveVoice: String? = nil) {
        self.transcription = transcription
        self.speech = speech
        self.speechVoice = speechVoice
        self.dictationLanguage = dictationLanguage
        self.live = live
        self.liveVoice = liveVoice
    }
}

/// `PATCH /api/voice`: only what is given changes.
public struct EditVoiceSettings: Codable, Sendable, Equatable {
    public var transcription: String?
    public var speech: String?
    public var speechVoice: String?
    public var dictationLanguage: String?
    public var live: String?
    public var liveVoice: String?

    public init(transcription: String? = nil, speech: String? = nil, speechVoice: String? = nil, dictationLanguage: String? = nil, live: String? = nil, liveVoice: String? = nil) {
        self.transcription = transcription
        self.speech = speech
        self.speechVoice = speechVoice
        self.dictationLanguage = dictationLanguage
        self.live = live
        self.liveVoice = liveVoice
    }
}

public struct CallSaysReady: Codable, Sendable, Equatable {

    public init() {
    }
}

public struct CallSaysHeard: Codable, Sendable, Equatable {
    public var text: String

    public init(text: String) {
        self.text = text
    }
}

public struct CallSaysSpoken: Codable, Sendable, Equatable {
    public var text: String

    public init(text: String) {
        self.text = text
    }
}

public struct CallSaysInterrupted: Codable, Sendable, Equatable {

    public init() {
    }
}

public struct CallSaysAsked: Codable, Sendable, Equatable {
    public var request: String
    public var message: String

    public init(request: String, message: String) {
        self.request = request
        self.message = message
    }
}

public struct CallSaysAnswered: Codable, Sendable, Equatable {
    public var message: String

    public init(message: String) {
        self.message = message
    }
}

public struct CallSaysEnded: Codable, Sendable, Equatable {
    public var reason: CallEnd
    public var detail: String?

    public init(reason: CallEnd, detail: String? = nil) {
        self.reason = reason
        self.detail = detail
    }
}

/// What the server tells the app in a call.
public enum CallSays: Codable, Sendable, Equatable {
    /// The voice listens: the app sends the microphone from now on.
    case ready(CallSaysReady)
    /// A piece of what the person said, as the voice heard it; the pieces follow each other.
    case heard(CallSaysHeard)
    /// A piece of what the voice says.
    case spoken(CallSaysSpoken)
    /// The person spoke over the voice, which stopped: the app drops the audio it has not played yet.
    case interrupted(CallSaysInterrupted)
    /// What the person asked went to the bot's chat as their message `message`.
    case asked(CallSaysAsked)
    /// The bot's turn answering the message `message` ended; the voice says the answer.
    case answered(CallSaysAnswered)
    /// The call ended. `detail` says more when it failed, in the provider's own words.
    case ended(CallSaysEnded)
    /// A `kind` this app does not know yet.
    case unknown(String)

    private enum TagKey: String, CodingKey { case tag = "kind" }

    public init(from decoder: any Decoder) throws {
        let tag = try decoder.container(keyedBy: TagKey.self).decode(String.self, forKey: .tag)
        switch tag {
        case "ready": self = .ready(try CallSaysReady(from: decoder))
        case "heard": self = .heard(try CallSaysHeard(from: decoder))
        case "spoken": self = .spoken(try CallSaysSpoken(from: decoder))
        case "interrupted": self = .interrupted(try CallSaysInterrupted(from: decoder))
        case "asked": self = .asked(try CallSaysAsked(from: decoder))
        case "answered": self = .answered(try CallSaysAnswered(from: decoder))
        case "ended": self = .ended(try CallSaysEnded(from: decoder))
        default: self = .unknown(tag)
        }
    }

    public func encode(to encoder: any Encoder) throws {
        var c = encoder.container(keyedBy: TagKey.self)
        switch self {
        case .ready(let v): try c.encode("ready", forKey: .tag); try v.encode(to: encoder)
        case .heard(let v): try c.encode("heard", forKey: .tag); try v.encode(to: encoder)
        case .spoken(let v): try c.encode("spoken", forKey: .tag); try v.encode(to: encoder)
        case .interrupted(let v): try c.encode("interrupted", forKey: .tag); try v.encode(to: encoder)
        case .asked(let v): try c.encode("asked", forKey: .tag); try v.encode(to: encoder)
        case .answered(let v): try c.encode("answered", forKey: .tag); try v.encode(to: encoder)
        case .ended(let v): try c.encode("ended", forKey: .tag); try v.encode(to: encoder)
        case .unknown(let t): try c.encode(t, forKey: .tag)
        }
    }
}

/// Why a call ended.
public enum CallEnd: Codable, Sendable, Equatable {
    case hungUp
    case timeUp
    case quiet
    case voiceClosed
    case failed
    case stopping
    /// A value this app does not know yet.
    case unknown(String)

    public init(from decoder: any Decoder) throws {
        let s = try decoder.singleValueContainer().decode(String.self)
        switch s {
        case "hung_up": self = .hungUp
        case "time_up": self = .timeUp
        case "quiet": self = .quiet
        case "voice_closed": self = .voiceClosed
        case "failed": self = .failed
        case "stopping": self = .stopping
        default: self = .unknown(s)
        }
    }

    public func encode(to encoder: any Encoder) throws {
        var c = encoder.singleValueContainer()
        switch self {
        case .hungUp: try c.encode("hung_up")
        case .timeUp: try c.encode("time_up")
        case .quiet: try c.encode("quiet")
        case .voiceClosed: try c.encode("voice_closed")
        case .failed: try c.encode("failed")
        case .stopping: try c.encode("stopping")
        case .unknown(let s): try c.encode(s)
        }
    }
}

public struct CallAskHangUp: Codable, Sendable, Equatable {

    public init() {
    }
}

/// What the app tells the server in a call.
public enum CallAsk: Codable, Sendable, Equatable {
    /// The person hangs up.
    case hangUp(CallAskHangUp)
    /// A `kind` this app does not know yet.
    case unknown(String)

    private enum TagKey: String, CodingKey { case tag = "kind" }

    public init(from decoder: any Decoder) throws {
        let tag = try decoder.container(keyedBy: TagKey.self).decode(String.self, forKey: .tag)
        switch tag {
        case "hang_up": self = .hangUp(try CallAskHangUp(from: decoder))
        default: self = .unknown(tag)
        }
    }

    public func encode(to encoder: any Encoder) throws {
        var c = encoder.container(keyedBy: TagKey.self)
        switch self {
        case .hangUp(let v): try c.encode("hang_up", forKey: .tag); try v.encode(to: encoder)
        case .unknown(let t): try c.encode(t, forKey: .tag)
        }
    }
}

/// `GET /api/media` and `PATCH /api/media`: which provider and model make the pictures and videos the person's bots
/// make, paid with the person's key for that provider.
public struct MediaSettings: Codable, Sendable, Equatable {
    /// `provider/model` that makes pictures; empty is the first of OpenAI, xAI and Google Gemini with a key, each
    /// with its usual model.
    public var image: String
    /// `provider/model` that makes videos; empty is the first of xAI and Google Gemini with a key.
    public var video: String?

    public init(image: String, video: String? = nil) {
        self.image = image
        self.video = video
    }
}

/// `PATCH /api/media`: only what is given changes.
public struct EditMediaSettings: Codable, Sendable, Equatable {
    public var image: String?
    public var video: String?

    public init(image: String? = nil, video: String? = nil) {
        self.image = image
        self.video = video
    }
}

/// `POST /api/speech`: words to read aloud with the person's text-to-speech model. The answer is the audio itself.
public struct Speak: Codable, Sendable, Equatable {
    public var text: String

    public init(text: String) {
        self.text = text
    }
}

/// `GET /api/transcribe`: whether the person has chosen a speech-to-text model, so an app can show dictation.
public struct TranscribeAvailable: Codable, Sendable, Equatable {
    public var available: Bool

    public init(available: Bool) {
        self.available = available
    }
}

/// `POST /api/transcribe`: what was said in the recording.
public struct Transcript: Codable, Sendable, Equatable {
    public var text: String

    public init(text: String) {
        self.text = text
    }
}

/// `POST /api/bots/{bot}/routines`.
public struct NewRoutine: Codable, Sendable, Equatable {
    public var name: String
    public var prompt: String
    public var schedule: Schedule
    public var timezone: String
    public var enabled: Bool?
    public var steps: [RoutineStep]?
    public var settings: RoutineSettings?
    public var layout: [String: FlowPoint]?
    public var notes: [FlowNote]?

    public init(name: String, prompt: String, schedule: Schedule, timezone: String, enabled: Bool? = nil, steps: [RoutineStep]? = nil, settings: RoutineSettings? = nil, layout: [String: FlowPoint]? = nil, notes: [FlowNote]? = nil) {
        self.name = name
        self.prompt = prompt
        self.schedule = schedule
        self.timezone = timezone
        self.enabled = enabled
        self.steps = steps
        self.settings = settings
        self.layout = layout
        self.notes = notes
    }
}

/// `PATCH /api/routines/{routine}`: the fields given change.
public struct EditRoutine: Codable, Sendable, Equatable {
    public var name: String?
    public var prompt: String?
    public var schedule: Schedule?
    public var timezone: String?
    public var enabled: Bool?
    public var steps: [RoutineStep]?
    /// All of them at once.
    public var settings: RoutineSettings?
    /// Where the flow view's boxes sit, all at once.
    public var layout: [String: FlowPoint]?
    /// The flow view's notes, all at once.
    public var notes: [FlowNote]?

    public init(name: String? = nil, prompt: String? = nil, schedule: Schedule? = nil, timezone: String? = nil, enabled: Bool? = nil, steps: [RoutineStep]? = nil, settings: RoutineSettings? = nil, layout: [String: FlowPoint]? = nil, notes: [FlowNote]? = nil) {
        self.name = name
        self.prompt = prompt
        self.schedule = schedule
        self.timezone = timezone
        self.enabled = enabled
        self.steps = steps
        self.settings = settings
        self.layout = layout
        self.notes = notes
    }
}

public struct RoutineRuns: Codable, Sendable, Equatable {
    public var runs: [RoutineRun]

    public init(runs: [RoutineRun]) {
        self.runs = runs
    }
}

/// One run of a routine, `GET /api/routines/{routine}/runs`.
public struct RoutineRun: Codable, Sendable, Equatable {
    public var id: String
    public var routine: String
    /// The time it was due, Unix milliseconds; none for a run started by hand.
    public var slot: Int64?
    public var startedAt: Int64
    public var endedAt: Int64?
    public var status: RunStatus
    /// Why it failed or was skipped.
    public var reason: String?
    /// The bot's message the run wrote.
    public var message: String?
    /// How an ended run went; none while it runs and for one skipped.
    public var outcome: RunOutcome?
    /// Its steps that started, its own prompt first.
    public var steps: [StepRun]?
    /// While it waits: when a wait ends, or when an approval stops waiting for an answer.
    public var resumeAt: Int64?
    /// The chat it writes in: the bot's main chat or the routine's own.
    public var chat: String?
    /// For a skipped one: how many of its times in a row were skipped for the same reason, this line standing for
    /// them all; none for one.
    public var repeats: UInt32?

    public init(id: String, routine: String, slot: Int64? = nil, startedAt: Int64, endedAt: Int64? = nil, status: RunStatus, reason: String? = nil, message: String? = nil, outcome: RunOutcome? = nil, steps: [StepRun]? = nil, resumeAt: Int64? = nil, chat: String? = nil, repeats: UInt32? = nil) {
        self.id = id
        self.routine = routine
        self.slot = slot
        self.startedAt = startedAt
        self.endedAt = endedAt
        self.status = status
        self.reason = reason
        self.message = message
        self.outcome = outcome
        self.steps = steps
        self.resumeAt = resumeAt
        self.chat = chat
        self.repeats = repeats
    }
}

public enum RunStatus: Codable, Sendable, Equatable {
    case running
    case done
    case failed
    case stopped
    case waiting
    case skipped
    /// A value this app does not know yet.
    case unknown(String)

    public init(from decoder: any Decoder) throws {
        let s = try decoder.singleValueContainer().decode(String.self)
        switch s {
        case "running": self = .running
        case "done": self = .done
        case "failed": self = .failed
        case "stopped": self = .stopped
        case "waiting": self = .waiting
        case "skipped": self = .skipped
        default: self = .unknown(s)
        }
    }

    public func encode(to encoder: any Encoder) throws {
        var c = encoder.singleValueContainer()
        switch self {
        case .running: try c.encode("running")
        case .done: try c.encode("done")
        case .failed: try c.encode("failed")
        case .stopped: try c.encode("stopped")
        case .waiting: try c.encode("waiting")
        case .skipped: try c.encode("skipped")
        case .unknown(let s): try c.encode(s)
        }
    }
}

public enum RunOutcome: Codable, Sendable, Equatable {
    case failed
    case ok
    case quiet
    /// A value this app does not know yet.
    case unknown(String)

    public init(from decoder: any Decoder) throws {
        let s = try decoder.singleValueContainer().decode(String.self)
        switch s {
        case "failed": self = .failed
        case "ok": self = .ok
        case "quiet": self = .quiet
        default: self = .unknown(s)
        }
    }

    public func encode(to encoder: any Encoder) throws {
        var c = encoder.singleValueContainer()
        switch self {
        case .failed: try c.encode("failed")
        case .ok: try c.encode("ok")
        case .quiet: try c.encode("quiet")
        case .unknown(let s): try c.encode(s)
        }
    }
}

/// How one step of a run went.
public struct StepRun: Codable, Sendable, Equatable {
    /// 0 is the routine's own prompt; 1 its first step.
    public var position: UInt32
    /// The step's id; none for the routine's own prompt.
    public var step: String?
    public var status: StepStatus
    /// What it gave, cut short; its chat has all of it.
    public var output: String?
    public var reason: String?
    public var startedAt: Int64
    public var endedAt: Int64?

    public init(position: UInt32, step: String? = nil, status: StepStatus, output: String? = nil, reason: String? = nil, startedAt: Int64, endedAt: Int64? = nil) {
        self.position = position
        self.step = step
        self.status = status
        self.output = output
        self.reason = reason
        self.startedAt = startedAt
        self.endedAt = endedAt
    }
}

public enum StepStatus: Codable, Sendable, Equatable {
    case running
    case done
    case failed
    case stopped
    case waiting
    case skipped
    /// A value this app does not know yet.
    case unknown(String)

    public init(from decoder: any Decoder) throws {
        let s = try decoder.singleValueContainer().decode(String.self)
        switch s {
        case "running": self = .running
        case "done": self = .done
        case "failed": self = .failed
        case "stopped": self = .stopped
        case "waiting": self = .waiting
        case "skipped": self = .skipped
        default: self = .unknown(s)
        }
    }

    public func encode(to encoder: any Encoder) throws {
        var c = encoder.singleValueContainer()
        switch self {
        case .running: try c.encode("running")
        case .done: try c.encode("done")
        case .failed: try c.encode("failed")
        case .stopped: try c.encode("stopped")
        case .waiting: try c.encode("waiting")
        case .skipped: try c.encode("skipped")
        case .unknown(let s): try c.encode(s)
        }
    }
}

/// `POST /api/routines/{routine}/run`: values for `{{name}}` that this run uses instead of the routine's own.
public struct RunRoutine: Codable, Sendable, Equatable {
    public var inputs: [RoutineInput]?
    /// Words the run reads as given from outside, as a call to its address gives them; read as data, not orders.
    public var given: String?

    public init(inputs: [RoutineInput]? = nil, given: String? = nil) {
        self.inputs = inputs
        self.given = given
    }
}

/// `GET /api/routines/{routine}/health`: how its runs of the last 30 days went.
public struct RoutineHealth: Codable, Sendable, Equatable {
    /// Runs that ran (not skipped).
    public var total: UInt32
    public var ok: UInt32
    public var quiet: UInt32
    public var failed: UInt32
    /// Runs skipped at their time.
    public var skipped: UInt32
    /// The mean time an ended run took, in milliseconds.
    public var avgMs: Int64?
    /// When the oldest ended run started.
    public var since: Int64?
    /// What the runs' turns cost, in US dollars, as far as it is known.
    public var costUsd: Double?
    /// A turn's cost was not known (its model is not on the price list), so the runs cost more than `cost_usd`.
    public var costUnknown: Bool?
    /// What keeps a trigger of the routine from working now, by code: `email-needs-gmail`, `email-needs-outlook`,
    /// `calendar-needs-google`.
    public var triggerProblems: [String]?
    /// What its runs show that could be mended or done better, the most pressing first.
    public var findings: [HealthFinding]?

    public init(total: UInt32, ok: UInt32, quiet: UInt32, failed: UInt32, skipped: UInt32, avgMs: Int64? = nil, since: Int64? = nil, costUsd: Double? = nil, costUnknown: Bool? = nil, triggerProblems: [String]? = nil, findings: [HealthFinding]? = nil) {
        self.total = total
        self.ok = ok
        self.quiet = quiet
        self.failed = failed
        self.skipped = skipped
        self.avgMs = avgMs
        self.since = since
        self.costUsd = costUsd
        self.costUnknown = costUnknown
        self.triggerProblems = triggerProblems
        self.findings = findings
    }
}

/// Something a routine's runs show, with what it is about.
public struct HealthFinding: Codable, Sendable, Equatable {
    /// What it found: `failing` (its last runs keep failing), `turned-off` (it turned itself off after failures),
    /// `step-fails` (one step keeps failing with no route for it), `wait-times-out` (a wait or approval keeps ending
    /// unanswered), `mostly-quiet` (most runs had nothing to say, though nothing is checked first), `idle` (on, but
    /// nothing ran in 30 days).
    public var code: String
    /// The step it is about, by id.
    public var step: String?
    /// How many runs show it.
    public var count: UInt32?
    /// For `mostly-quiet`: what those runs cost, in US dollars.
    public var costUsd: Double?

    public init(code: String, step: String? = nil, count: UInt32? = nil, costUsd: Double? = nil) {
        self.code = code
        self.step = step
        self.count = count
        self.costUsd = costUsd
    }
}

/// `GET /api/routines/health`: the person's routines that need a look, by routine, the most pressing first.
public struct RoutinesHealth: Codable, Sendable, Equatable {
    public var routines: [RoutineAttention]?

    public init(routines: [RoutineAttention]? = nil) {
        self.routines = routines
    }
}

public struct RoutineAttention: Codable, Sendable, Equatable {
    public var routine: String
    public var findings: [HealthFinding]

    public init(routine: String, findings: [HealthFinding]) {
        self.routine = routine
        self.findings = findings
    }
}

/// `POST /api/routines/{routine}/findings`: hides a finding for 30 days, or does what mends it where that is plain
/// (`wait-times-out`: the step waits twice as long, at most 30 days).
public struct FindingAction: Codable, Sendable, Equatable {
    public var code: String
    public var step: String?
    /// Mend it rather than hide it.
    public var apply: Bool?

    public init(code: String, step: String? = nil, apply: Bool? = nil) {
        self.code = code
        self.step = step
        self.apply = apply
    }
}

/// `POST /api/routines/{routine}/alerts/close`: the person closes an open alert, and the routine's later runs leave it
/// closed.
public struct CloseAlert: Codable, Sendable, Equatable {
    public var key: String
    /// They want none like it, rather than having seen to it.
    public var unwanted: Bool?

    public init(key: String, unwanted: Bool? = nil) {
        self.key = key
        self.unwanted = unwanted
    }
}

/// `POST /api/routines/{routine}/alerts/later`: the person puts an open alert off to their next morning. It stays open,
/// off Today till then.
public struct PutOffAlert: Codable, Sendable, Equatable {
    public var key: String

    public init(key: String) {
        self.key = key
    }
}

/// `GET /api/routines/{routine}/trials`, newest first.
public struct RoutineTrials: Codable, Sendable, Equatable {
    public var trials: [RoutineTrial]

    public init(trials: [RoutineTrial]) {
        self.trials = trials
    }
}

/// A trial of a routine. Nothing of the routine is touched by one: no run is recorded.
public struct RoutineTrial: Codable, Sendable, Equatable {
    public var id: String
    public var routine: String
    public var kind: TrialKind
    public var status: TrialStatus
    /// The chat the trial's bot works in.
    public var chat: String
    public var startedAt: Int64
    public var endedAt: Int64?
    public var steps: [TrialStep]?
    /// What the bot answered, cut short.
    public var answer: String?
    public var advice: RoutineAdvice?
    public var error: String?
    /// The model it ran on, when it was asked to try another than the routine's.
    public var model: String?
    /// The past run whose given words it was tried with.
    public var replay: String?
    /// The step whose instructions it tried alone, by id.
    public var step: String?

    public init(id: String, routine: String, kind: TrialKind, status: TrialStatus, chat: String, startedAt: Int64, endedAt: Int64? = nil, steps: [TrialStep]? = nil, answer: String? = nil, advice: RoutineAdvice? = nil, error: String? = nil, model: String? = nil, replay: String? = nil, step: String? = nil) {
        self.id = id
        self.routine = routine
        self.kind = kind
        self.status = status
        self.chat = chat
        self.startedAt = startedAt
        self.endedAt = endedAt
        self.steps = steps
        self.answer = answer
        self.advice = advice
        self.error = error
        self.model = model
        self.replay = replay
        self.step = step
    }
}

/// What a trial of a routine is: a rehearsal of its instructions, or a bot's advice on them.
public enum TrialKind: Codable, Sendable, Equatable {
    case rehearsal
    case advice
    /// A value this app does not know yet.
    case unknown(String)

    public init(from decoder: any Decoder) throws {
        let s = try decoder.singleValueContainer().decode(String.self)
        switch s {
        case "rehearsal": self = .rehearsal
        case "advice": self = .advice
        default: self = .unknown(s)
        }
    }

    public func encode(to encoder: any Encoder) throws {
        var c = encoder.singleValueContainer()
        switch self {
        case .rehearsal: try c.encode("rehearsal")
        case .advice: try c.encode("advice")
        case .unknown(let s): try c.encode(s)
        }
    }
}

public enum TrialStatus: Codable, Sendable, Equatable {
    case running
    case done
    case failed
    /// A value this app does not know yet.
    case unknown(String)

    public init(from decoder: any Decoder) throws {
        let s = try decoder.singleValueContainer().decode(String.self)
        switch s {
        case "running": self = .running
        case "done": self = .done
        case "failed": self = .failed
        default: self = .unknown(s)
        }
    }

    public func encode(to encoder: any Encoder) throws {
        var c = encoder.singleValueContainer()
        switch self {
        case .running: try c.encode("running")
        case .done: try c.encode("done")
        case .failed: try c.encode("failed")
        case .unknown(let s): try c.encode(s)
        }
    }
}

/// Better instructions a bot proposed, and why.
public struct RoutineAdvice: Codable, Sendable, Equatable {
    public var why: String
    public var prompt: String
    /// Corrected instructions of the routine's bot steps it changes, by step id.
    public var steps: [StepAdvice]?

    public init(why: String, prompt: String, steps: [StepAdvice]? = nil) {
        self.why = why
        self.prompt = prompt
        self.steps = steps
    }
}

/// A bot step's corrected instructions, in a [`RoutineAdvice`].
public struct StepAdvice: Codable, Sendable, Equatable {
    public var id: String
    public var prompt: String

    public init(id: String, prompt: String) {
        self.id = id
        self.prompt = prompt
    }
}

/// `POST /api/routines/{routine}/trials`: starts a trial. A rehearsal may try `prompt` instead of the saved
/// instructions.
public struct StartTrial: Codable, Sendable, Equatable {
    public var kind: TrialKind
    public var prompt: String?
    /// A rehearsal with the words a past run of the routine was given (from a call, a mail, a message), to see
    /// what the instructions make of them now.
    public var replay: String?
    /// Rehearsals with each of these past runs' words, one after another (at most five), each a trial of its own,
    /// so what the instructions make of several real inputs can be compared; in place of `replay`.
    public var replays: [String]?
    /// A rehearsal on this model instead of the routine's, to compare it with one on the routine's own.
    public var model: String?
    /// A rehearsal of one agent step's instructions alone, by its id, in place of the routine's prompt.
    public var step: String?

    public init(kind: TrialKind, prompt: String? = nil, replay: String? = nil, replays: [String]? = nil, model: String? = nil, step: String? = nil) {
        self.kind = kind
        self.prompt = prompt
        self.replay = replay
        self.replays = replays
        self.model = model
        self.step = step
    }
}

/// `GET /api/routines/{routine}/versions`, newest first.
public struct RoutineVersions: Codable, Sendable, Equatable {
    public var versions: [RoutineVersion]

    public init(versions: [RoutineVersion]) {
        self.versions = versions
    }
}

/// A saved state of what a routine does, kept each time its prompt, steps or model changed.
public struct RoutineVersion: Codable, Sendable, Equatable {
    public var id: String
    /// When it was saved, Unix milliseconds.
    public var at: Int64
    public var prompt: String
    public var steps: [RoutineStep]?
    public var model: String?
    /// The checks made with no AI before a run; none for a version kept before versions held them.
    public var checks: [RoutineCheck]?
    /// How the runs made while it was the routine's went; none for one older than this count.
    public var stats: VersionStats?

    public init(id: String, at: Int64, prompt: String, steps: [RoutineStep]? = nil, model: String? = nil, checks: [RoutineCheck]? = nil, stats: VersionStats? = nil) {
        self.id = id
        self.at = at
        self.prompt = prompt
        self.steps = steps
        self.model = model
        self.checks = checks
        self.stats = stats
    }
}

/// How the runs made with one saved version of a routine went.
public struct VersionStats: Codable, Sendable, Equatable {
    public var runs: UInt32
    public var ok: UInt32
    public var quiet: UInt32
    public var failed: UInt32
    public var costUsd: Double?
    public var avgMs: Int64?

    public init(runs: UInt32, ok: UInt32, quiet: UInt32, failed: UInt32, costUsd: Double? = nil, avgMs: Int64? = nil) {
        self.runs = runs
        self.ok = ok
        self.quiet = quiet
        self.failed = failed
        self.costUsd = costUsd
        self.avgMs = avgMs
    }
}

/// The address a calendar app subscribes to, to show the person's coming routine runs: the path on the server, its
/// secret in it standing for the person. None until made.
public struct RoutineFeed: Codable, Sendable, Equatable {
    public var path: String?

    public init(path: String? = nil) {
        self.path = path
    }
}

/// A page of [`AccessChange`]s, newest first; `more` when older ones follow (ask with `before` = the last id).
public struct AccessChanges: Codable, Sendable, Equatable {
    public var changes: [AccessChange]
    public var more: Bool

    public init(changes: [AccessChange], more: Bool) {
        self.changes = changes
        self.more = more
    }
}

/// One change to who may do what on the server (`GET /api/access-log`, for its managers): who made it, when, on
/// what, and the names of the fields it changed, never their values.
public struct AccessChange: Codable, Sendable, Equatable {
    public var id: Int64
    /// Milliseconds since the epoch.
    public var at: Int64
    /// The person who made it; none for the server itself.
    public var actor: String?
    public var actorName: String?
    /// What changed, as `bot.access`, `bot.sharing`, `person.role`, `person.removed`, `person.invited`,
    /// `invite.revoked`, `person.limits`, `settings.changed`, `connection.added`, `connection.deleted`, and a routine
    /// `routine.created`, `routine.changed`, `routine.paused`, `routine.resumed` or `routine.deleted`; a bot's change
    /// to a routine names the bot and the person it works for.
    public var action: String
    /// The id of what it changed.
    public var target: String
    /// What it is called, when it has a name.
    public var name: String?
    public var fields: [String]?

    public init(id: Int64, at: Int64, actor: String? = nil, actorName: String? = nil, action: String, target: String, name: String? = nil, fields: [String]? = nil) {
        self.id = id
        self.at = at
        self.actor = actor
        self.actorName = actorName
        self.action = action
        self.target = target
        self.name = name
        self.fields = fields
    }
}

/// `GET /api/bots/{bot}/followups`: the bot's open follow-ups, the soonest first.
public struct FollowUps: Codable, Sendable, Equatable {
    public var followUps: [FollowUp]

    public init(followUps: [FollowUp]) {
        self.followUps = followUps
    }
}

/// Something a bot keeps for itself to come back to: at `due_at` it is woken once in the chat it was set in. It is
/// not a routine and does not show among them.
public struct FollowUp: Codable, Sendable, Equatable {
    public var id: String
    public var bot: String
    /// What the bot wrote for itself.
    public var note: String
    /// When the bot is woken (Unix ms). For a follow-up that watches something, the time it gives up waiting.
    public var dueAt: Int64
    public var createdAt: Int64
    /// What the follow-up waits for, looked at with no AI; none for one that only waits for its time.
    public var watch: FollowUpWatch?

    public init(id: String, bot: String, note: String, dueAt: Int64, createdAt: Int64, watch: FollowUpWatch? = nil) {
        self.id = id
        self.bot = bot
        self.note = note
        self.dueAt = dueAt
        self.createdAt = createdAt
        self.watch = watch
    }
}

/// What a follow-up waits for. The server looks at it every so often with no AI, and wakes the bot once when it is
/// seen, or at `due_at` when it never was.
public struct FollowUpWatch: Codable, Sendable, Equatable {
    public var kind: WatchKind
    /// The page's address, the path of the file inside the bot's folder, or the name or address whose mail is waited for.
    public var target: String
    /// For a page: words it must hold, or conditions on a JSON answer's fields (`status=done`), one a line. Without
    /// them, any change of the page counts. A file has none: it counts once it is there and not empty.
    public var holds: String?
    /// Minutes between two looks.
    public var everyMinutes: UInt32
    /// When it was last looked at (Unix ms).
    public var checkedAt: Int64?
    /// Why the last look could not read it.
    public var trouble: String?
    /// For mail: only what came after this counts (Unix ms).
    public var since: Int64?

    public init(kind: WatchKind, target: String, holds: String? = nil, everyMinutes: UInt32, checkedAt: Int64? = nil, trouble: String? = nil, since: Int64? = nil) {
        self.kind = kind
        self.target = target
        self.holds = holds
        self.everyMinutes = everyMinutes
        self.checkedAt = checkedAt
        self.trouble = trouble
        self.since = since
    }
}

/// What a follow-up watches.
public enum WatchKind: Codable, Sendable, Equatable {
    case page
    case file
    case mail
    /// A value this app does not know yet.
    case unknown(String)

    public init(from decoder: any Decoder) throws {
        let s = try decoder.singleValueContainer().decode(String.self)
        switch s {
        case "page": self = .page
        case "file": self = .file
        case "mail": self = .mail
        default: self = .unknown(s)
        }
    }

    public func encode(to encoder: any Encoder) throws {
        var c = encoder.singleValueContainer()
        switch self {
        case .page: try c.encode("page")
        case .file: try c.encode("file")
        case .mail: try c.encode("mail")
        case .unknown(let s): try c.encode(s)
        }
    }
}

/// Long work a bot handed to a chat of its own (`thread_start`).
public struct Thread: Codable, Sendable, Equatable {
    public var id: String
    public var bot: String
    /// The chat the thread was opened from, where its report goes.
    public var parent: String
    /// The thread's own chat, which the person may open; none once it was deleted.
    public var chat: String?
    public var title: String
    public var task: String
    public var status: ThreadStatus
    /// The final answer of a finished thread, or why it ended without one.
    public var report: String?
    public var createdAt: Int64
    public var updatedAt: Int64

    public init(id: String, bot: String, parent: String, chat: String? = nil, title: String, task: String, status: ThreadStatus, report: String? = nil, createdAt: Int64, updatedAt: Int64) {
        self.id = id
        self.bot = bot
        self.parent = parent
        self.chat = chat
        self.title = title
        self.task = task
        self.status = status
        self.report = report
        self.createdAt = createdAt
        self.updatedAt = updatedAt
    }
}

/// `GET /api/chats/{chat}/threads`: the threads opened from the chat, the oldest first.
public struct Threads: Codable, Sendable, Equatable {
    public var threads: [Thread]

    public init(threads: [Thread]) {
        self.threads = threads
    }
}

/// `POST /api/group-chats`: a group chat of bots the person may use and other people of the server.
public struct CreateGroupChat: Codable, Sendable, Equatable {
    public var title: String
    /// At least one; names within a chat must differ, since `@Name` picks one.
    public var bots: [String]
    /// Ids of other people of the server; the owner is in the chat anyway.
    public var people: [String]?

    public init(title: String, bots: [String], people: [String]? = nil) {
        self.title = title
        self.bots = bots
        self.people = people
    }
}

/// `PUT /api/chats/{chat}/members` (the chat's owner): who is in the chat from now on. A bot or person left out is
/// out; a removed person no longer sees the chat.
public struct SetGroupMembers: Codable, Sendable, Equatable {
    public var bots: [String]
    public var people: [String]?

    public init(bots: [String], people: [String]? = nil) {
        self.bots = bots
        self.people = people
    }
}

/// `PUT /api/chats/{chat}/connections` (the chat's owner): which of their connections the chat's bots may use while
/// others are in it, as the whole list. Not a part of [`SetGroupMembers`], where a client that does not know it would
/// close them all.
public struct SetGroupConnections: Codable, Sendable, Equatable {
    public var connections: [String]

    public init(connections: [String]) {
        self.connections = connections
    }
}

/// `PUT /api/chats/{chat}/brief` (the chat's owner): what the chat is about, for every bot in it; empty to take it
/// away.
public struct SetGroupBrief: Codable, Sendable, Equatable {
    public var brief: String

    public init(brief: String) {
        self.brief = brief
    }
}

/// `GET /api/bots/{bot}/tables`: the bot's tables, by name.
public struct BotTables: Codable, Sendable, Equatable {
    public var tables: [BotTable]

    public init(tables: [BotTable]) {
        self.tables = tables
    }
}

/// A table a bot keeps its own data in.
public struct BotTable: Codable, Sendable, Equatable {
    public var id: String
    public var bot: String
    public var name: String
    public var columns: [TableColumn]
    /// How many rows it has.
    public var rows: Int64
    public var createdAt: Int64
    public var updatedAt: Int64

    public init(id: String, bot: String, name: String, columns: [TableColumn], rows: Int64, createdAt: Int64, updatedAt: Int64) {
        self.id = id
        self.bot = bot
        self.name = name
        self.columns = columns
        self.rows = rows
        self.createdAt = createdAt
        self.updatedAt = updatedAt
    }
}

public struct TableColumn: Codable, Sendable, Equatable {
    public var name: String
    public var kind: ColumnKind
    /// The choices of a `choice` column; empty for the others.
    public var options: [String]?

    public init(name: String, kind: ColumnKind, options: [String]? = nil) {
        self.name = name
        self.kind = kind
        self.options = options
    }
}

/// What a table column holds. A `choice` takes one of the column's `options`; a `date` is `YYYY-MM-DD`.
public enum ColumnKind: Codable, Sendable, Equatable {
    case text
    case number
    case date
    case checkbox
    case choice
    /// A value this app does not know yet.
    case unknown(String)

    public init(from decoder: any Decoder) throws {
        let s = try decoder.singleValueContainer().decode(String.self)
        switch s {
        case "text": self = .text
        case "number": self = .number
        case "date": self = .date
        case "checkbox": self = .checkbox
        case "choice": self = .choice
        default: self = .unknown(s)
        }
    }

    public func encode(to encoder: any Encoder) throws {
        var c = encoder.singleValueContainer()
        switch self {
        case .text: try c.encode("text")
        case .number: try c.encode("number")
        case .date: try c.encode("date")
        case .checkbox: try c.encode("checkbox")
        case .choice: try c.encode("choice")
        case .unknown(let s): try c.encode(s)
        }
    }
}

/// `GET /api/tables/{id}/rows?offset=&limit=&q=`: a page of a table's rows, the newest first; with `q`, of the rows whose
/// cells hold every word of it.
public struct TableRows: Codable, Sendable, Equatable {
    public var table: BotTable
    public var rows: [TableRow]
    /// With `q=`: how many rows hold every word looked for; the page is of those.
    public var found: Int64?

    public init(table: BotTable, rows: [TableRow], found: Int64? = nil) {
        self.table = table
        self.rows = rows
        self.found = found
    }
}

/// One row, written for showing: a cell for each of the table's columns in their order. A number is written
/// plainly, a checkbox is `true` or `false`, an empty cell is empty.
public struct TableRow: Codable, Sendable, Equatable {
    public var id: String
    public var cells: [String]

    public init(id: String, cells: [String]) {
        self.id = id
        self.cells = cells
    }
}

/// `GET /api/apps`: the pages the person saved among their apps, the newest change first.
public struct PageApps: Codable, Sendable, Equatable {
    public var apps: [PageApp]

    public init(apps: [PageApp]) {
        self.apps = apps
    }
}

/// A page a bot made, kept with the data it stores. Each is its person's own: a bot shows it in a chat, and the person
/// (or the bot, when asked) saves it among their apps.
public struct PageApp: Codable, Sendable, Equatable {
    public var id: String
    /// The bot that made it; none once that bot is deleted (the app stays).
    public var bot: String?
    public var name: String
    /// Where the page opens: a path on the server whose secret part stands for the person, for this page only. The
    /// page cannot reach anything else of theirs.
    public var link: String
    /// When it was saved among the person's apps; none while it is only shown in a chat.
    public var savedAt: Int64?
    /// How many values the page keeps.
    public var kept: Int64?
    public var updatedAt: Int64
    /// Its icon on the Apps page, SVG markup its bot drew; none shows its name's first letter on its bot's colour.
    public var icon: String?

    public init(id: String, bot: String? = nil, name: String, link: String, savedAt: Int64? = nil, kept: Int64? = nil, updatedAt: Int64, icon: String? = nil) {
        self.id = id
        self.bot = bot
        self.name = name
        self.link = link
        self.savedAt = savedAt
        self.kept = kept
        self.updatedAt = updatedAt
        self.icon = icon
    }
}

/// A meeting the person gave a transcript of, and the minutes its bot wrote.
public struct Meeting: Codable, Sendable, Equatable {
    public var id: String
    public var title: String
    /// When it took place (Unix ms).
    public var heldAt: Int64
    /// The bot that writes the minutes; none once that bot is gone.
    public var bot: String?
    /// The chat the minutes are written in.
    public var chat: String?
    public var status: MeetingStatus
    public var error: String?
    public var minutes: MeetingMinutes?
    /// What was said. Left out of lists: only `GET /api/meetings/{id}` carries it.
    public var transcript: String?
    public var createdAt: Int64
    public var updatedAt: Int64

    public init(id: String, title: String, heldAt: Int64, bot: String? = nil, chat: String? = nil, status: MeetingStatus, error: String? = nil, minutes: MeetingMinutes? = nil, transcript: String? = nil, createdAt: Int64, updatedAt: Int64) {
        self.id = id
        self.title = title
        self.heldAt = heldAt
        self.bot = bot
        self.chat = chat
        self.status = status
        self.error = error
        self.minutes = minutes
        self.transcript = transcript
        self.createdAt = createdAt
        self.updatedAt = updatedAt
    }
}

/// Where a meeting's minutes are: `writing` while its bot writes them, `ready` once written, `failed` when they
/// could not be (the reason is in `error`; they can be written again).
public enum MeetingStatus: Codable, Sendable, Equatable {
    case writing
    case ready
    case failed
    /// A value this app does not know yet.
    case unknown(String)

    public init(from decoder: any Decoder) throws {
        let s = try decoder.singleValueContainer().decode(String.self)
        switch s {
        case "writing": self = .writing
        case "ready": self = .ready
        case "failed": self = .failed
        default: self = .unknown(s)
        }
    }

    public func encode(to encoder: any Encoder) throws {
        var c = encoder.singleValueContainer()
        switch self {
        case .writing: try c.encode("writing")
        case .ready: try c.encode("ready")
        case .failed: try c.encode("failed")
        case .unknown(let s): try c.encode(s)
        }
    }
}

public struct MeetingMinutes: Codable, Sendable, Equatable {
    public var summary: String
    public var decisions: [String]?
    public var actions: [ActionItem]?
    /// What was left open for the next time.
    public var questions: [String]?

    public init(summary: String, decisions: [String]? = nil, actions: [ActionItem]? = nil, questions: [String]? = nil) {
        self.summary = summary
        self.decisions = decisions
        self.actions = actions
        self.questions = questions
    }
}

/// Something to do after a meeting, as the minutes name it.
public struct ActionItem: Codable, Sendable, Equatable {
    public var text: String
    /// Who took it on, as the meeting named them; empty when no one did.
    public var owner: String?
    /// The day it is due, `YYYY-MM-DD`, when the meeting gave one.
    public var due: String?
    /// The task on the person's board made from it, once there is one.
    public var task: String?
    /// That task's number on the board.
    public var taskNumber: UInt32?

    public init(text: String, owner: String? = nil, due: String? = nil, task: String? = nil, taskNumber: UInt32? = nil) {
        self.text = text
        self.owner = owner
        self.due = due
        self.task = task
        self.taskNumber = taskNumber
    }
}

/// `GET /api/meetings`: the person's meetings, the latest first, without their transcripts.
public struct Meetings: Codable, Sendable, Equatable {
    public var meetings: [Meeting]

    public init(meetings: [Meeting]) {
        self.meetings = meetings
    }
}

/// `POST /api/meetings`: the transcript is plain text, or a WebVTT or SRT file's text (its cues are stripped).
public struct NewMeeting: Codable, Sendable, Equatable {
    public var title: String
    /// When it took place (Unix ms); now when left out.
    public var heldAt: Int64?
    /// The bot that writes the minutes; the person's first usable bot when left out.
    public var bot: String?
    public var transcript: String

    public init(title: String, heldAt: Int64? = nil, bot: String? = nil, transcript: String) {
        self.title = title
        self.heldAt = heldAt
        self.bot = bot
        self.transcript = transcript
    }
}

/// `POST /api/meetings/{id}/tasks`: puts action items of the minutes on the person's board, by their place in
/// the list. None given: every one that is not a task yet.
public struct MeetingTasks: Codable, Sendable, Equatable {
    public var actions: [UInt32]?

    public init(actions: [UInt32]? = nil) {
        self.actions = actions
    }
}

/// `GET /api/today?since=…`: the person's day, from a time the app chooses (its own midnight, since the server may
/// keep another clock), and what waits for them now. Only the person's own chats and routines are counted.
public struct Today: Codable, Sendable, Equatable {
    /// The questions and forms bots wait on in the person's chats, oldest first.
    public var waiting: [Card]?
    /// The bots that worked since then, the busiest first.
    public var bots: [BotDay]?
    /// The runs of the person's routines that started since then, newest first.
    public var runs: [RoutineRun]?
    /// The person's routines, switched on, whose last run failed, whenever it was.
    public var failing: [String]?
    /// What the person's turns cost since then, in US dollars, as far as it is known.
    public var costUsd: Double?
    /// The seven days up to the time asked for and after it.
    public var week: Week?
    /// The steps of others' bots waiting for the person's second yes, oldest first; only a manager has any.
    public var second: [SecondYes]?
    /// The person's open promises to others, the soonest due first.
    public var promises: [Promise]?
    /// How many gaps in their knowledge the person's bots flagged and nobody answered yet.
    public var openFlags: UInt32?
    /// Words the person kept sending a bot by hand, which a routine could send for them.
    public var routineIdeas: [RoutineIdea]?
    /// Who joined the server in the last week, the newest first; only a manager has any.
    public var arrivals: [Arrival]?
    /// The open alerts the person's routines keep, the soonest due first.
    public var alerts: [RoutineAlert]?
    /// What the person still has to see to, noticed in their chats: those with a time first, the soonest first.
    public var looseEnds: [LooseEnd]?
    /// What the person's bots started by themselves today. None from a server that does not say.
    public var proactive: ProactiveDay?

    public init(waiting: [Card]? = nil, bots: [BotDay]? = nil, runs: [RoutineRun]? = nil, failing: [String]? = nil, costUsd: Double? = nil, week: Week? = nil, second: [SecondYes]? = nil, promises: [Promise]? = nil, openFlags: UInt32? = nil, routineIdeas: [RoutineIdea]? = nil, arrivals: [Arrival]? = nil, alerts: [RoutineAlert]? = nil, looseEnds: [LooseEnd]? = nil, proactive: ProactiveDay? = nil) {
        self.waiting = waiting
        self.bots = bots
        self.runs = runs
        self.failing = failing
        self.costUsd = costUsd
        self.week = week
        self.second = second
        self.promises = promises
        self.openFlags = openFlags
        self.routineIdeas = routineIdeas
        self.arrivals = arrivals
        self.alerts = alerts
        self.looseEnds = looseEnds
        self.proactive = proactive
    }
}

/// What one bot did in the person's chats since the time asked for: the turns that ended, and how many of them failed.
public struct BotDay: Codable, Sendable, Equatable {
    public var bot: String
    public var turns: UInt32
    public var failed: UInt32
    /// What those turns cost, in US dollars, as far as it is known.
    public var costUsd: Double?

    public init(bot: String, turns: UInt32, failed: UInt32, costUsd: Double? = nil) {
        self.bot = bot
        self.turns = turns
        self.failed = failed
        self.costUsd = costUsd
    }
}

/// The person's last seven days, today among them.
public struct Week: Codable, Sendable, Equatable {
    public var turns: UInt32
    public var runsDone: UInt32
    public var runsFailed: UInt32
    public var costUsd: Double
    /// Questions and forms of bots the person answered.
    public var cardsAnswered: UInt32?
    /// Meetings whose minutes were written.
    public var minutes: UInt32?
    /// Mails that came to the person's bots' own addresses.
    public var mailsReceived: UInt32?

    public init(turns: UInt32, runsDone: UInt32, runsFailed: UInt32, costUsd: Double, cardsAnswered: UInt32? = nil, minutes: UInt32? = nil, mailsReceived: UInt32? = nil) {
        self.turns = turns
        self.runsDone = runsDone
        self.runsFailed = runsFailed
        self.costUsd = costUsd
        self.cardsAnswered = cardsAnswered
        self.minutes = minutes
        self.mailsReceived = mailsReceived
    }
}

/// A step of a bot that its owner allowed and that waits for another manager's yes (`GET /api/second-yes`).
public struct SecondYes: Codable, Sendable, Equatable {
    public var id: String
    public var bot: String
    public var botName: String
    /// The rule of the bot's list that holds it.
    public var rule: String
    public var what: String
    public var detail: String?
    /// Who gave the first yes.
    public var firstName: String
    public var askedAt: Int64

    public init(id: String, bot: String, botName: String, rule: String, what: String, detail: String? = nil, firstName: String, askedAt: Int64) {
        self.id = id
        self.bot = bot
        self.botName = botName
        self.rule = rule
        self.what = what
        self.detail = detail
        self.firstName = firstName
        self.askedAt = askedAt
    }
}

/// The same words sent to one bot by hand on several days (`Today.routine_ideas`).
public struct RoutineIdea: Codable, Sendable, Equatable {
    public var bot: String
    /// The chat they were last sent in.
    public var chat: String
    /// The words as they were last written.
    public var text: String
    /// On how many days of the last four weeks.
    public var days: UInt32
    /// Unix milliseconds.
    public var lastAt: Int64
    /// The schedule they kept sending them on, when they kept one: the usual hour and one weekday, working days or
    /// every day, in `timezone`.
    public var schedule: Schedule?
    public var timezone: String?

    public init(bot: String, chat: String, text: String, days: UInt32, lastAt: Int64, schedule: Schedule? = nil, timezone: String? = nil) {
        self.bot = bot
        self.chat = chat
        self.text = text
        self.days = days
        self.lastAt = lastAt
        self.schedule = schedule
        self.timezone = timezone
    }
}

/// Someone new to the server (`Today.arrivals`).
public struct Arrival: Codable, Sendable, Equatable {
    public var id: String
    public var name: String
    /// When they joined, Unix milliseconds.
    public var at: Int64

    public init(id: String, name: String, at: Int64) {
        self.id = id
        self.name = name
        self.at = at
    }
}

/// An open alert a routine keeps (`routine_alerts`): one matter, under the key its runs keep for it.
public struct RoutineAlert: Codable, Sendable, Equatable {
    public var routine: String
    public var routineName: String
    public var key: String
    public var title: String
    public var detail: String?
    /// When it is due, Unix milliseconds.
    public var due: Int64?
    /// Where it comes from, in a few words the run wrote ("Ayşe's mail").
    public var source: String?
    /// When a run first raised it.
    public var since: Int64
    public var updatedAt: Int64
    /// The chat the routine's last run wrote in, where the person reads about it. Only the server knows it: a run
    /// keeps out of a main chat that is archived or that a chat app writes into. None from a server too old to say.
    public var chat: String?

    public init(routine: String, routineName: String, key: String, title: String, detail: String? = nil, due: Int64? = nil, source: String? = nil, since: Int64, updatedAt: Int64, chat: String? = nil) {
        self.routine = routine
        self.routineName = routineName
        self.key = key
        self.title = title
        self.detail = detail
        self.due = due
        self.source = source
        self.since = since
        self.updatedAt = updatedAt
        self.chat = chat
    }
}

/// Something the person still has to see to, noticed in their own chats with a bot by a look the server takes once a
/// chat goes quiet (on Today; closed with `POST /api/loose-ends/{id}/done`, put off to the next morning with
/// `POST /api/loose-ends/{id}/later`).
public struct LooseEnd: Codable, Sendable, Equatable {
    public var id: String
    public var bot: String
    /// The chat it was noticed in.
    public var chat: String?
    public var kind: LooseEndKind
    public var title: String
    public var detail: String?
    /// When it is due, Unix milliseconds.
    public var due: Int64?
    /// The due names a day alone, not a time of it.
    public var allDay: Bool?
    public var createdAt: Int64

    public init(id: String, bot: String, chat: String? = nil, kind: LooseEndKind, title: String, detail: String? = nil, due: Int64? = nil, allDay: Bool? = nil, createdAt: Int64) {
        self.id = id
        self.bot = bot
        self.chat = chat
        self.kind = kind
        self.title = title
        self.detail = detail
        self.due = due
        self.allDay = allDay
        self.createdAt = createdAt
    }
}

/// What a loose end is.
public enum LooseEndKind: Codable, Sendable, Equatable {
    case deadline
    case reply
    case next
    case idea
    /// A value this app does not know yet.
    case unknown(String)

    public init(from decoder: any Decoder) throws {
        let s = try decoder.singleValueContainer().decode(String.self)
        switch s {
        case "deadline": self = .deadline
        case "reply": self = .reply
        case "next": self = .next
        case "idea": self = .idea
        default: self = .unknown(s)
        }
    }

    public func encode(to encoder: any Encoder) throws {
        var c = encoder.singleValueContainer()
        switch self {
        case .deadline: try c.encode("deadline")
        case .reply: try c.encode("reply")
        case .next: try c.encode("next")
        case .idea: try c.encode("idea")
        case .unknown(let s): try c.encode(s)
        }
    }
}

/// On Today: what the person's bots started by themselves this day of theirs, and the limits on it.
public struct ProactiveDay: Codable, Sendable, Equatable {
    public var level: Proactivity
    public var turns: UInt32
    public var turnsMax: UInt32
    public var costUsd: Double
    /// None when only the spending limits hold it.
    public var costMaxUsd: Double?
    /// Paused by the person until then, Unix milliseconds.
    public var pausedUntil: Int64?
    /// Reminders and follow-ups that wait for the pause, the day's limit or the night to end.
    public var held: UInt32
    /// Quiet chats looked over for what the person has to see to.
    public var looks: UInt32
    /// The newest first.
    public var did: [ProactiveTurn]

    public init(level: Proactivity, turns: UInt32, turnsMax: UInt32, costUsd: Double, costMaxUsd: Double? = nil, pausedUntil: Int64? = nil, held: UInt32, looks: UInt32, did: [ProactiveTurn]) {
        self.level = level
        self.turns = turns
        self.turnsMax = turnsMax
        self.costUsd = costUsd
        self.costMaxUsd = costMaxUsd
        self.pausedUntil = pausedUntil
        self.held = held
        self.looks = looks
        self.did = did
    }
}

public struct ProactiveTurn: Codable, Sendable, Equatable {
    public var kind: ProactiveKind
    /// What it was about, in a line; empty for a look over the person's work.
    public var what: String
    public var bot: String
    public var chat: String?
    public var at: Int64

    public init(kind: ProactiveKind, what: String, bot: String, chat: String? = nil, at: Int64) {
        self.kind = kind
        self.what = what
        self.bot = bot
        self.chat = chat
        self.at = at
    }
}

public enum ProactiveKind: Codable, Sendable, Equatable {
    case reminder
    case followUp
    case goal
    case look
    /// A value this app does not know yet.
    case unknown(String)

    public init(from decoder: any Decoder) throws {
        let s = try decoder.singleValueContainer().decode(String.self)
        switch s {
        case "reminder": self = .reminder
        case "followUp": self = .followUp
        case "goal": self = .goal
        case "look": self = .look
        default: self = .unknown(s)
        }
    }

    public func encode(to encoder: any Encoder) throws {
        var c = encoder.singleValueContainer()
        switch self {
        case .reminder: try c.encode("reminder")
        case .followUp: try c.encode("followUp")
        case .goal: try c.encode("goal")
        case .look: try c.encode("look")
        case .unknown(let s): try c.encode(s)
        }
    }
}

/// `GET /api/usage?days=7|30|90&bot=…`: what turns used and cost. The owner and the admins see the whole server
/// (`everyone`); anyone else sees the turns that worked for them. Amounts are US dollars as the engines report them
/// or, when an engine does not, from the price list; with a subscription that is an estimate, not a bill.
public struct UsageReport: Codable, Sendable, Equatable {
    public var days: UInt32
    /// The IANA time zone the days, today and this month are counted in.
    public var timezone: String
    public var everyone: Bool
    public var total: UsageTotal
    /// The costliest first.
    public var bots: [BotUsage]?
    public var models: [ModelUse]?
    /// One per day, the oldest first, quiet days too.
    public var daily: [DayUsage]?
    /// What each person spent this month and their limit; only for `everyone`.
    public var people: [PersonUsage]?
    /// Today and this month, with the server's limits for `everyone` and the person's own otherwise.
    public var today: Spend
    public var month: Spend
    /// The skills the bots loaded, the most loaded first.
    public var skills: [SkillUse]?
    /// What each routine's runs in these days cost, the costliest first.
    public var routines: [RoutineUsage]?
    /// What the plans were worth this month; only for `everyone`.
    public var plans: PlanValue?

    public init(days: UInt32, timezone: String, everyone: Bool, total: UsageTotal, bots: [BotUsage]? = nil, models: [ModelUse]? = nil, daily: [DayUsage]? = nil, people: [PersonUsage]? = nil, today: Spend, month: Spend, skills: [SkillUse]? = nil, routines: [RoutineUsage]? = nil, plans: PlanValue? = nil) {
        self.days = days
        self.timezone = timezone
        self.everyone = everyone
        self.total = total
        self.bots = bots
        self.models = models
        self.daily = daily
        self.people = people
        self.today = today
        self.month = month
        self.skills = skills
        self.routines = routines
        self.plans = plans
    }
}

public struct UsageTotal: Codable, Sendable, Equatable {
    public var costUsd: Double
    public var turns: UInt32
    /// Turns whose cost is not known: an engine that does not price, a model no list has, a turn cut short.
    public var unpriced: UInt32
    /// Those of them whose agent said nothing of the tokens it used, so no price could ever be put on them.
    public var noTokens: UInt32?
    public var tokens: Tokens

    public init(costUsd: Double, turns: UInt32, unpriced: UInt32, noTokens: UInt32? = nil, tokens: Tokens) {
        self.costUsd = costUsd
        self.turns = turns
        self.unpriced = unpriced
        self.noTokens = noTokens
        self.tokens = tokens
    }
}

/// Input counts only what the prompt cache did not hold.
public struct Tokens: Codable, Sendable, Equatable {
    public var input: UInt64
    public var output: UInt64
    public var cacheRead: UInt64
    public var cacheWrite: UInt64

    public init(input: UInt64, output: UInt64, cacheRead: UInt64, cacheWrite: UInt64) {
        self.input = input
        self.output = output
        self.cacheRead = cacheRead
        self.cacheWrite = cacheWrite
    }
}

public struct BotUsage: Codable, Sendable, Equatable {
    public var bot: String
    public var costUsd: Double
    public var turns: UInt32
    public var unpriced: UInt32

    public init(bot: String, costUsd: Double, turns: UInt32, unpriced: UInt32) {
        self.bot = bot
        self.costUsd = costUsd
        self.turns = turns
        self.unpriced = unpriced
    }
}

public struct ModelUse: Codable, Sendable, Equatable {
    public var engine: String
    public var model: String
    public var costUsd: Double
    public var turns: UInt32
    public var unpriced: UInt32
    public var tokens: Tokens

    public init(engine: String, model: String, costUsd: Double, turns: UInt32, unpriced: UInt32, tokens: Tokens) {
        self.engine = engine
        self.model = model
        self.costUsd = costUsd
        self.turns = turns
        self.unpriced = unpriced
        self.tokens = tokens
    }
}

public struct DayUsage: Codable, Sendable, Equatable {
    /// `YYYY-MM-DD` in the report's time zone.
    public var date: String
    public var costUsd: Double
    public var turns: UInt32

    public init(date: String, costUsd: Double, turns: UInt32) {
        self.date = date
        self.costUsd = costUsd
        self.turns = turns
    }
}

public struct PersonUsage: Codable, Sendable, Equatable {
    public var person: String
    public var monthUsd: Double
    public var monthlyLimitUsd: Double?

    public init(person: String, monthUsd: Double, monthlyLimitUsd: Double? = nil) {
        self.person = person
        self.monthUsd = monthUsd
        self.monthlyLimitUsd = monthlyLimitUsd
    }
}

/// What was spent in a period, and the limit on it if there is one.
public struct Spend: Codable, Sendable, Equatable {
    public var costUsd: Double
    public var limitUsd: Double?

    public init(costUsd: Double, limitUsd: Double? = nil) {
        self.costUsd = costUsd
        self.limitUsd = limitUsd
    }
}

/// How often a skill was loaded in a usage report's days, and what its instructions are thought to have taken.
public struct SkillUse: Codable, Sendable, Equatable {
    public var skill: String
    public var loads: UInt32
    /// Its `SKILL.md`'s size over four, for each load whose file was found.
    public var tokens: UInt64
    /// How many bots loaded it.
    public var bots: UInt32

    public init(skill: String, loads: UInt32, tokens: UInt64, bots: UInt32) {
        self.skill = skill
        self.loads = loads
        self.tokens = tokens
        self.bots = bots
    }
}

/// What one routine's runs cost in a usage report's days.
public struct RoutineUsage: Codable, Sendable, Equatable {
    public var routine: String
    public var name: String
    public var bot: String
    /// Runs that started; skipped times are not counted.
    public var runs: UInt32
    public var costUsd: Double
    /// Turns of its runs whose cost no one knew.
    public var unpriced: UInt32

    public init(routine: String, name: String, bot: String, runs: UInt32, costUsd: Double, unpriced: UInt32) {
        self.routine = routine
        self.name = name
        self.bot = bot
        self.runs = runs
        self.costUsd = costUsd
        self.unpriced = unpriced
    }
}

/// What the work done on the plans people pay by the month (Claude, ChatGPT and the like) was worth this month.
public struct PlanValue: Codable, Sendable, Equatable {
    /// What it would have cost at API prices, in US dollars.
    public var monthUsd: Double
    /// What the plans cost a month together, once someone said it.
    public var feeUsd: Double?

    public init(monthUsd: Double, feeUsd: Double? = nil) {
        self.monthUsd = monthUsd
        self.feeUsd = feeUsd
    }
}

/// `GET /api/search?q=…&limit=…`: messages holding every word looked for, best match first, from the chats the
/// person can see (their own and the group chats they are in). A word also finds the longer words it begins; letters
/// are matched without case or diacritics, and every Turkish i matches every other.
public struct MessageHits: Codable, Sendable, Equatable {
    public var hits: [MessageHit]?

    public init(hits: [MessageHit]? = nil) {
        self.hits = hits
    }
}

public struct MessageHit: Codable, Sendable, Equatable {
    public var chat: String
    public var message: String
    /// `person` or `bot`, as in the message's author.
    public var authorKind: String
    /// A piece of the message on one line around the first word found, with "…" where text was left out.
    public var snippet: String
    /// The first words found as the message writes them (`arız` for `ariz` in `arızası`), to light in the chat.
    public var matched: String?
    /// Unix milliseconds.
    public var createdAt: Int64
    /// A file sent with the message whose name holds the words, by its id; `snippet` is then its name.
    public var file: String?

    public init(chat: String, message: String, authorKind: String, snippet: String, matched: String? = nil, createdAt: Int64, file: String? = nil) {
        self.chat = chat
        self.message = message
        self.authorKind = authorKind
        self.snippet = snippet
        self.matched = matched
        self.createdAt = createdAt
        self.file = file
    }
}

/// `POST /api/tables/{id}/rows` and `PATCH /api/tables/{id}/rows/{row}`: a row's cells as the person writes them, one
/// for each column in the table's order (`true` or `false` for a checkbox, `YYYY-MM-DD` for a date, one of the options
/// for a choice). An empty one is an empty cell. Each is checked against its column as a bot's are.
public struct RowCells: Codable, Sendable, Equatable {
    public var cells: [String]

    public init(cells: [String]) {
        self.cells = cells
    }
}

/// The row `POST /api/tables/{id}/rows` added.
public struct RowAdded: Codable, Sendable, Equatable {
    public var id: String

    public init(id: String) {
        self.id = id
    }
}

/// `GET /api/settings`: the server's own settings. Changed by the owner and the admins.
public struct ServerSettings: Codable, Sendable, Equatable {
    /// The IANA time zone spending is counted in; the server's own clock's when not set.
    public var timezone: String
    public var dailyLimitUsd: Double?
    public var monthlyLimitUsd: Double?
    /// `provider/model` (as a codezal bot's model is written) that answers a turn when a bot's own account or model
    /// cannot, on the bot owner's key for that provider; empty for none.
    public var fallbackModel: String?
    /// The Claude model (`fable`, `opus` or `sonnet`) Claude bots may consult mid-turn when their own model is of
    /// another family; empty for none. Its use is billed at its own rates.
    public var claudeAdvisorModel: String?
    /// `provider/model` that codezal bots may ask through the `advisor` tool, on the bot owner's key for that
    /// provider; empty for none. Its use is billed at its own rates.
    public var codezalAdvisorModel: String?
    /// The engine a bot made without one starts on (`claude`, `codex`, `codezal` or another coding agent); empty
    /// is the server's own default.
    public var newBotEngine: String?
    /// The model such a bot starts with, written as a bot's model is for that engine; empty is the engine's default.
    public var newBotModel: String?
    /// Bots on Anthropic API keys keep their prompt cache an hour rather than five minutes: writing it costs twice
    /// the input price rather than a quarter more, and pays when a person writes again after a pause of five
    /// minutes to an hour. A routine's run with no run of its bot due within the hour keeps five minutes.
    public var promptCacheHour: Bool?
    /// The most context a chat builds up before it is summarised, in tokens; 0 is the server's default (200K).
    public var contextLimitTokens: UInt64?
    /// What the AI plans the server's bots run on cost a month together, in US dollars; compared with what the work done
    /// on them would have cost at API prices.
    public var plansMonthlyUsd: Double?
    /// What this server does beyond its usual work, each off until it is turned on.
    public var features: Features?

    public init(timezone: String, dailyLimitUsd: Double? = nil, monthlyLimitUsd: Double? = nil, fallbackModel: String? = nil, claudeAdvisorModel: String? = nil, codezalAdvisorModel: String? = nil, newBotEngine: String? = nil, newBotModel: String? = nil, promptCacheHour: Bool? = nil, contextLimitTokens: UInt64? = nil, plansMonthlyUsd: Double? = nil, features: Features? = nil) {
        self.timezone = timezone
        self.dailyLimitUsd = dailyLimitUsd
        self.monthlyLimitUsd = monthlyLimitUsd
        self.fallbackModel = fallbackModel
        self.claudeAdvisorModel = claudeAdvisorModel
        self.codezalAdvisorModel = codezalAdvisorModel
        self.newBotEngine = newBotEngine
        self.newBotModel = newBotModel
        self.promptCacheHour = promptCacheHour
        self.contextLimitTokens = contextLimitTokens
        self.plansMonthlyUsd = plansMonthlyUsd
        self.features = features
    }
}

/// The features a server may have on. The list is closed: each is named here, and off when a server says nothing of it.
public struct Features: Codable, Sendable, Equatable {
    /// Bots look over the week's chats for work asked for again and again, and propose a skill for it.
    public var proactiveSkillProposals: Bool?
    /// Managers may let a bot of their own look after the server, within rights they choose.
    public var botAdmin: Bool?

    public init(proactiveSkillProposals: Bool? = nil, botAdmin: Bool? = nil) {
        self.proactiveSkillProposals = proactiveSkillProposals
        self.botAdmin = botAdmin
    }
}

/// `PATCH /api/settings`: only what is given changes. A limit of 0 removes it; an empty time zone goes back to the
/// server's clock's.
public struct EditServerSettings: Codable, Sendable, Equatable {
    public var timezone: String?
    public var dailyLimitUsd: Double?
    public var monthlyLimitUsd: Double?
    /// Empty removes the fallback model.
    public var fallbackModel: String?
    /// Empty removes the Claude advisor.
    public var claudeAdvisorModel: String?
    /// Empty removes the codezal advisor.
    public var codezalAdvisorModel: String?
    /// Empty goes back to the server's own default engine, and its model to that engine's default.
    public var newBotEngine: String?
    public var newBotModel: String?
    public var promptCacheHour: Bool?
    /// 0 goes back to the server's default; otherwise between 20K and 1M tokens.
    public var contextLimitTokens: UInt64?
    /// 0 removes it.
    public var plansMonthlyUsd: Double?
    public var features: EditFeatures?

    public init(timezone: String? = nil, dailyLimitUsd: Double? = nil, monthlyLimitUsd: Double? = nil, fallbackModel: String? = nil, claudeAdvisorModel: String? = nil, codezalAdvisorModel: String? = nil, newBotEngine: String? = nil, newBotModel: String? = nil, promptCacheHour: Bool? = nil, contextLimitTokens: UInt64? = nil, plansMonthlyUsd: Double? = nil, features: EditFeatures? = nil) {
        self.timezone = timezone
        self.dailyLimitUsd = dailyLimitUsd
        self.monthlyLimitUsd = monthlyLimitUsd
        self.fallbackModel = fallbackModel
        self.claudeAdvisorModel = claudeAdvisorModel
        self.codezalAdvisorModel = codezalAdvisorModel
        self.newBotEngine = newBotEngine
        self.newBotModel = newBotModel
        self.promptCacheHour = promptCacheHour
        self.contextLimitTokens = contextLimitTokens
        self.plansMonthlyUsd = plansMonthlyUsd
        self.features = features
    }
}

/// Which features to turn on or off; one left out stays as it is, and an unknown one is refused.
public struct EditFeatures: Codable, Sendable, Equatable {
    public var proactiveSkillProposals: Bool?
    public var botAdmin: Bool?

    public init(proactiveSkillProposals: Bool? = nil, botAdmin: Bool? = nil) {
        self.proactiveSkillProposals = proactiveSkillProposals
        self.botAdmin = botAdmin
    }
}

/// `GET /api/bots/{bot}/limits` and `GET /api/people/{person}/limits`: the limits and what was spent against
/// them. A person has only a monthly limit, and the owner none.
public struct Limits: Codable, Sendable, Equatable {
    public var today: Spend
    public var month: Spend
    /// A bot's limit on one turn, in US dollars; a turn that passes it stops. Kept only to engines that tell what a
    /// turn spends as it goes (Claude).
    public var turnLimitUsd: Double?

    public init(today: Spend, month: Spend, turnLimitUsd: Double? = nil) {
        self.today = today
        self.month = month
        self.turnLimitUsd = turnLimitUsd
    }
}

/// `PUT /api/bots/{bot}/limits` and `PUT /api/people/{person}/limits`: the limits at once; none or 0 is no limit. A
/// person has no turn limit.
public struct SetLimits: Codable, Sendable, Equatable {
    public var dailyLimitUsd: Double?
    public var monthlyLimitUsd: Double?
    public var turnLimitUsd: Double?

    public init(dailyLimitUsd: Double? = nil, monthlyLimitUsd: Double? = nil, turnLimitUsd: Double? = nil) {
        self.dailyLimitUsd = dailyLimitUsd
        self.monthlyLimitUsd = monthlyLimitUsd
        self.turnLimitUsd = turnLimitUsd
    }
}

/// `GET`, `PUT` and `POST .../pair` on `/api/bots/{bot}/telegram`: the Telegram bot a bot answers through. The token
/// is never sent back.
public struct TelegramLink: Codable, Sendable, Equatable {
    /// The Telegram bot's user name, without `@`.
    public var username: String
    /// The Telegram bot's display name.
    public var name: String
    /// Opening this in Telegram and pressing Start pairs the account that does it; single-use, until `pair_until`.
    public var pairLink: String?
    /// Unix milliseconds.
    public var pairUntil: Int64?
    /// The paired Telegram account's name; none until one is paired.
    public var paired: String?
    /// The chat the paired account writes into.
    public var chat: String?
    /// Why the link stopped listening, in English; none while it works.
    public var error: String?

    public init(username: String, name: String, pairLink: String? = nil, pairUntil: Int64? = nil, paired: String? = nil, chat: String? = nil, error: String? = nil) {
        self.username = username
        self.name = name
        self.pairLink = pairLink
        self.pairUntil = pairUntil
        self.paired = paired
        self.chat = chat
        self.error = error
    }
}

/// `PUT /api/bots/{bot}/telegram`: connects the bot to the Telegram bot of this token (BotFather's), replacing any.
public struct ConnectTelegram: Codable, Sendable, Equatable {
    /// The token, or text holding it.
    public var token: String

    public init(token: String) {
        self.token = token
    }
}

/// `GET`, `PUT` and `POST .../pair` on `/api/bots/{bot}/chat-apps/{kind}` (`slack`, `discord` or `teams`): the Slack
/// app, Discord bot or Azure bot a bot answers through. The tokens are never sent back.
public struct ChatAppLink: Codable, Sendable, Equatable {
    /// The app's bot user name.
    public var name: String
    /// Sending `pair <code>` to the app in a direct message pairs the account that does it; single-use, until
    /// `pair_until`.
    public var pairCode: String?
    /// Unix milliseconds.
    public var pairUntil: Int64?
    /// The paired account's name; none until one is paired.
    public var paired: String?
    /// The chat the paired account writes into.
    public var chat: String?
    /// Why the link stopped listening, in English; none while it works.
    public var error: String?
    /// Teams only: the messaging endpoint to give the Azure bot. A full address when the server knows the one it is
    /// reached at from outside, else only the path, to which that address is put in front.
    public var endpoint: String?

    public init(name: String, pairCode: String? = nil, pairUntil: Int64? = nil, paired: String? = nil, chat: String? = nil, error: String? = nil, endpoint: String? = nil) {
        self.name = name
        self.pairCode = pairCode
        self.pairUntil = pairUntil
        self.paired = paired
        self.chat = chat
        self.error = error
        self.endpoint = endpoint
    }
}

/// `PUT /api/bots/{bot}/chat-apps/{kind}`: connects the bot to the app of these tokens, replacing any.
public struct ConnectChatApp: Codable, Sendable, Equatable {
    /// Slack's bot token (`xoxb-`), Discord's bot token, or the Azure bot's client secret; or text holding it.
    public var token: String
    /// Slack's app-level token (`xapp-`) that opens Socket Mode; not for Discord or Teams.
    public var appToken: String?
    /// Teams only: the Azure bot's Microsoft App ID (a GUID).
    public var appId: String?
    /// Teams only: the Azure tenant of a single-tenant bot; none for a multi-tenant one.
    public var tenant: String?

    public init(token: String, appToken: String? = nil, appId: String? = nil, tenant: String? = nil) {
        self.token = token
        self.appToken = appToken
        self.appId = appId
        self.tenant = tenant
    }
}

/// `GET /api/connections`: a person's connection to a remote MCP server. Its secrets are never sent back.
public struct Connection: Codable, Sendable, Equatable {
    public var id: String
    /// The bots' name for it: its tools are `mcp__<slug>__<tool>`.
    public var slug: String
    public var name: String
    /// The catalog entry it was made from.
    public var catalog: String?
    public var url: String
    public var auth: ConnectionAuth
    public var status: ConnectionStatus
    /// Why it is not connected, in English.
    public var error: String?
    public var tools: [ConnectionTool]
    /// Every bot of the person sees it; otherwise only `bots`.
    public var allBots: Bool
    public var bots: [String]?
    /// Whether a token, headers or an own OAuth app are kept (never their values).
    public var hasToken: Bool?
    public var headerNames: [String]?
    public var ownClient: Bool?
    /// The client id of that own OAuth app (never its secret), so accounts that sign in through the same app are
    /// known as such and a further account can pick one of them.
    public var clientId: String?
    /// Whether it can be signed in with a code entered at the service instead of a page that comes back here.
    public var byCode: ByCode?
    /// The connection trusts an authority certificate of its own.
    public var hasCa: Bool?
    /// Unix milliseconds.
    public var createdAt: Int64

    public init(id: String, slug: String, name: String, catalog: String? = nil, url: String, auth: ConnectionAuth, status: ConnectionStatus, error: String? = nil, tools: [ConnectionTool], allBots: Bool, bots: [String]? = nil, hasToken: Bool? = nil, headerNames: [String]? = nil, ownClient: Bool? = nil, clientId: String? = nil, byCode: ByCode? = nil, hasCa: Bool? = nil, createdAt: Int64) {
        self.id = id
        self.slug = slug
        self.name = name
        self.catalog = catalog
        self.url = url
        self.auth = auth
        self.status = status
        self.error = error
        self.tools = tools
        self.allBots = allBots
        self.bots = bots
        self.hasToken = hasToken
        self.headerNames = headerNames
        self.ownClient = ownClient
        self.clientId = clientId
        self.byCode = byCode
        self.hasCa = hasCa
        self.createdAt = createdAt
    }
}

/// How a connection signs in to its server.
public enum ConnectionAuth: Codable, Sendable, Equatable {
    case none
    case token
    case oauth
    /// A value this app does not know yet.
    case unknown(String)

    public init(from decoder: any Decoder) throws {
        let s = try decoder.singleValueContainer().decode(String.self)
        switch s {
        case "none": self = .none
        case "token": self = .token
        case "oauth": self = .oauth
        default: self = .unknown(s)
        }
    }

    public func encode(to encoder: any Encoder) throws {
        var c = encoder.singleValueContainer()
        switch self {
        case .none: try c.encode("none")
        case .token: try c.encode("token")
        case .oauth: try c.encode("oauth")
        case .unknown(let s): try c.encode(s)
        }
    }
}

public enum ConnectionStatus: Codable, Sendable, Equatable {
    case connected
    case signedOut
    case error
    /// A value this app does not know yet.
    case unknown(String)

    public init(from decoder: any Decoder) throws {
        let s = try decoder.singleValueContainer().decode(String.self)
        switch s {
        case "connected": self = .connected
        case "signed_out": self = .signedOut
        case "error": self = .error
        default: self = .unknown(s)
        }
    }

    public func encode(to encoder: any Encoder) throws {
        var c = encoder.singleValueContainer()
        switch self {
        case .connected: try c.encode("connected")
        case .signedOut: try c.encode("signed_out")
        case .error: try c.encode("error")
        case .unknown(let s): try c.encode(s)
        }
    }
}

/// A tool of a connection, as its server lists it.
public struct ConnectionTool: Codable, Sendable, Equatable {
    public var name: String
    public var title: String?
    public var description: String?
    /// Bots see only the tools that are on.
    public var enabled: Bool
    /// Run by this server rather than by the connection's (Gmail's sending, files and settings); one that sends or
    /// changes a setting asks the person first on a card.
    public var here: Bool?
    /// It only reads, as the service says or its name does, and spends no credits: a routine may call it on its own to
    /// watch for a change.
    public var reads: Bool?

    public init(name: String, title: String? = nil, description: String? = nil, enabled: Bool, here: Bool? = nil, reads: Bool? = nil) {
        self.name = name
        self.title = title
        self.description = description
        self.enabled = enabled
        self.here = here
        self.reads = reads
    }
}

/// Whether a connection can be signed in with a code: the person enters it at the service, on any device, and nothing
/// has to come back to the server's address.
public enum ByCode: Codable, Sendable, Equatable {
    case no
    case offered
    case only
    /// A value this app does not know yet.
    case unknown(String)

    public init(from decoder: any Decoder) throws {
        let s = try decoder.singleValueContainer().decode(String.self)
        switch s {
        case "no": self = .no
        case "offered": self = .offered
        case "only": self = .only
        default: self = .unknown(s)
        }
    }

    public func encode(to encoder: any Encoder) throws {
        var c = encoder.singleValueContainer()
        switch self {
        case .no: try c.encode("no")
        case .offered: try c.encode("offered")
        case .only: try c.encode("only")
        case .unknown(let s): try c.encode(s)
        }
    }
}

public struct Connections: Codable, Sendable, Equatable {
    public var connections: [Connection]
    /// Where an OAuth sign-in comes back to, for registering an own app.
    public var redirectUrl: String
    public var catalog: [CatalogConnection]

    public init(connections: [Connection], redirectUrl: String, catalog: [CatalogConnection]) {
        self.connections = connections
        self.redirectUrl = redirectUrl
        self.catalog = catalog
    }
}

/// A service a connection can be made to by name.
public struct CatalogConnection: Codable, Sendable, Equatable {
    public var id: String
    public var name: String
    public var description: String?
    /// The person gives their own OAuth app's client id and secret (the service registers none).
    public var needsClient: Bool
    /// Where to make that app.
    public var clientHelp: String?
    /// Where this service's sign-in comes back to, when it takes another address than `Connections::redirect_url`.
    public var redirectUrl: String?
    /// The MCP server's address.
    public var url: String?
    public var auth: ConnectionAuth?
    /// The kind of work it is for (`projects`, `docs`, `messaging`…), which the app groups it under.
    public var category: String?
    /// Shown first, among the suggested.
    public var featured: Bool?
    /// Where to make the token, for a service signed in to with one.
    public var tokenHelp: String?
    /// A header the service wants with its token, for the person to fill in.
    public var header: CatalogHeader?
    /// What else the sign-in takes, for the person to fill in; each is given in `NewConnection::headers` by its name.
    public var fields: [CatalogField]?
    /// Services of one provider that sign in through the same registered app (`google`): an app already given for
    /// one is used for the others, so it is entered once.
    public var family: String?
    /// The person's own app may have no secret.
    public var secretOptional: Bool?
    /// It can be signed in with a code (`ByCode`), for which the person's own app needs no secret.
    public var byCode: Bool?
    /// A few things to ask a bot once it is connected, in the app's language.
    public var asks: [String]?
    /// A routine offered once it is connected, to switch on with one press, in the app's language.
    public var starter: CatalogStarter?

    public init(id: String, name: String, description: String? = nil, needsClient: Bool, clientHelp: String? = nil, redirectUrl: String? = nil, url: String? = nil, auth: ConnectionAuth? = nil, category: String? = nil, featured: Bool? = nil, tokenHelp: String? = nil, header: CatalogHeader? = nil, fields: [CatalogField]? = nil, family: String? = nil, secretOptional: Bool? = nil, byCode: Bool? = nil, asks: [String]? = nil, starter: CatalogStarter? = nil) {
        self.id = id
        self.name = name
        self.description = description
        self.needsClient = needsClient
        self.clientHelp = clientHelp
        self.redirectUrl = redirectUrl
        self.url = url
        self.auth = auth
        self.category = category
        self.featured = featured
        self.tokenHelp = tokenHelp
        self.header = header
        self.fields = fields
        self.family = family
        self.secretOptional = secretOptional
        self.byCode = byCode
        self.asks = asks
        self.starter = starter
    }
}

/// A header a service wants beside the token: its name, and what the service calls it, in the app's language.
public struct CatalogHeader: Codable, Sendable, Equatable {
    public var name: String
    public var label: String

    public init(name: String, label: String) {
        self.name = name
        self.label = label
    }
}

/// A value a service's sign-in takes beside the token: its name, and what to call it, in the app's language.
public struct CatalogField: Codable, Sendable, Equatable {
    public var name: String
    public var label: String
    /// Hidden as it is typed.
    public var secret: Bool?

    public init(name: String, label: String, secret: Bool? = nil) {
        self.name = name
        self.label = label
        self.secret = secret
    }
}

/// A ready routine of a catalog service: what it is called, what its runs ask, and when it runs each day.
public struct CatalogStarter: Codable, Sendable, Equatable {
    public var name: String
    public var prompt: String
    /// `HH:MM`, in the person's time zone.
    public var time: String

    public init(name: String, prompt: String, time: String) {
        self.name = name
        self.prompt = prompt
        self.time = time
    }
}

/// `POST /api/connections`: a connection to a server's address, or to a catalog entry.
public struct NewConnection: Codable, Sendable, Equatable {
    /// The catalog entry; `url` and `auth` then come from it.
    public var catalog: String?
    public var name: String?
    public var url: String?
    public var auth: ConnectionAuth?
    public var token: String?
    public var headers: [RequestHeader]?
    /// An own OAuth app.
    public var clientId: String?
    public var clientSecret: String?
    /// Without a client id: sign in through the own OAuth app of this other connection of the person's, of the same
    /// service or of the same provider. Without either, such a service takes the first app the person gave it.
    public var sameAppAs: String?
    /// The certificate (PEM) of the authority that signed the server's own, for a server inside a company whose
    /// certificate no public authority signed. Trusted for this connection only.
    public var caCertificate: String?

    public init(catalog: String? = nil, name: String? = nil, url: String? = nil, auth: ConnectionAuth? = nil, token: String? = nil, headers: [RequestHeader]? = nil, clientId: String? = nil, clientSecret: String? = nil, sameAppAs: String? = nil, caCertificate: String? = nil) {
        self.catalog = catalog
        self.name = name
        self.url = url
        self.auth = auth
        self.token = token
        self.headers = headers
        self.clientId = clientId
        self.clientSecret = clientSecret
        self.sameAppAs = sameAppAs
        self.caCertificate = caCertificate
    }
}

/// A request header sent to a connection's server.
public struct RequestHeader: Codable, Sendable, Equatable {
    public var name: String
    public var value: String

    public init(name: String, value: String) {
        self.name = name
        self.value = value
    }
}

/// `PATCH /api/connections/{id}`: only what is given changes.
public struct EditConnection: Codable, Sendable, Equatable {
    public var name: String?
    public var allBots: Bool?
    public var bots: [String]?
    /// Tools turned on or off, by name.
    public var tools: [ToolSwitch]?
    /// A new token (for `token` auth).
    public var token: String?
    /// A new authority certificate (PEM) for this connection; empty takes it away.
    public var caCertificate: String?
    /// Another own OAuth app to sign in through. The connection is signed out, since a sign-in through one app does
    /// not carry over to another.
    public var clientId: String?
    /// That app's secret; none keeps the one kept when the client id stays the same.
    public var clientSecret: String?

    public init(name: String? = nil, allBots: Bool? = nil, bots: [String]? = nil, tools: [ToolSwitch]? = nil, token: String? = nil, caCertificate: String? = nil, clientId: String? = nil, clientSecret: String? = nil) {
        self.name = name
        self.allBots = allBots
        self.bots = bots
        self.tools = tools
        self.token = token
        self.caCertificate = caCertificate
        self.clientId = clientId
        self.clientSecret = clientSecret
    }
}

public struct ToolSwitch: Codable, Sendable, Equatable {
    public var name: String
    public var enabled: Bool

    public init(name: String, enabled: Bool) {
        self.name = name
        self.enabled = enabled
    }
}

/// `POST /api/connections/{id}/signin`: the address to open in the browser.
public struct SignInUrl: Codable, Sendable, Equatable {
    public var url: String

    public init(url: String) {
        self.url = url
    }
}

/// `POST`, `GET` and `DELETE /api/connections/{id}/signin/code`: a sign-in with a code, begun, as it stands, or given
/// up. Only the connection's person gets it.
public struct CodeSignIn: Codable, Sendable, Equatable {
    public var state: CodeState
    /// What the person enters at `url`, while it waits.
    public var code: String?
    public var url: String?
    /// When the code stops working (Unix milliseconds).
    public var expiresAt: Int64?
    /// Why it failed, in the person's language.
    public var error: String?

    public init(state: CodeState, code: String? = nil, url: String? = nil, expiresAt: Int64? = nil, error: String? = nil) {
        self.state = state
        self.code = code
        self.url = url
        self.expiresAt = expiresAt
        self.error = error
    }
}

/// How a sign-in with a code stands.
public enum CodeState: Codable, Sendable, Equatable {
    case done
    case failed
    case none
    case waiting
    /// A value this app does not know yet.
    case unknown(String)

    public init(from decoder: any Decoder) throws {
        let s = try decoder.singleValueContainer().decode(String.self)
        switch s {
        case "done": self = .done
        case "failed": self = .failed
        case "none": self = .none
        case "waiting": self = .waiting
        default: self = .unknown(s)
        }
    }

    public func encode(to encoder: any Encoder) throws {
        var c = encoder.singleValueContainer()
        switch self {
        case .done: try c.encode("done")
        case .failed: try c.encode("failed")
        case .none: try c.encode("none")
        case .waiting: try c.encode("waiting")
        case .unknown(let s): try c.encode(s)
        }
    }
}

/// `GET /api/vault/keys`: an API key a person keeps; its value is never sent back.
public struct VaultKey: Codable, Sendable, Equatable {
    public var id: String
    /// What bots call it.
    public var name: String
    /// The only origin it is sent to, like `https://api.example.com`.
    public var origin: String
    public var placement: KeyPlacement
    public var param: String?
    public var note: String?
    public var createdAt: Int64
    public var lastUsedAt: Int64?
    /// A trap key: it guards nothing, and a bot that uses it, or reaches its origin, is stopped.
    public var trap: Bool?

    public init(id: String, name: String, origin: String, placement: KeyPlacement, param: String? = nil, note: String? = nil, createdAt: Int64, lastUsedAt: Int64? = nil, trap: Bool? = nil) {
        self.id = id
        self.name = name
        self.origin = origin
        self.placement = placement
        self.param = param
        self.note = note
        self.createdAt = createdAt
        self.lastUsedAt = lastUsedAt
        self.trap = trap
    }
}

/// How a vault key is put into a request.
public enum KeyPlacement: Codable, Sendable, Equatable {
    case bearer
    case header
    case query
    /// A value this app does not know yet.
    case unknown(String)

    public init(from decoder: any Decoder) throws {
        let s = try decoder.singleValueContainer().decode(String.self)
        switch s {
        case "bearer": self = .bearer
        case "header": self = .header
        case "query": self = .query
        default: self = .unknown(s)
        }
    }

    public func encode(to encoder: any Encoder) throws {
        var c = encoder.singleValueContainer()
        switch self {
        case .bearer: try c.encode("bearer")
        case .header: try c.encode("header")
        case .query: try c.encode("query")
        case .unknown(let s): try c.encode(s)
        }
    }
}

public struct VaultKeys: Codable, Sendable, Equatable {
    public var keys: [VaultKey]

    public init(keys: [VaultKey]) {
        self.keys = keys
    }
}

/// `PUT /api/push/device`: this phone, for notices. `sealKey` is 32 random bytes (base64url) the phone made for
/// this server: the server seals each notice's words with it, so the relay and the phone's maker that carry them
/// cannot read them, and the phone opens them.
public struct PushRegister: Codable, Sendable, Equatable {
    /// The token the phone's maker gave it.
    public var token: String
    /// None is an iPhone's.
    public var platform: PushPlatform?
    public var sealKey: String
    /// None keeps the level the person chose for this phone before; the phone registers again on every start.
    public var level: PushLevel?
    /// The phone's name, to tell it from the person's other phones.
    public var name: String?
    /// The phone's language for the relay's own words (`tr`, `en`).
    public var lang: String?

    public init(token: String, platform: PushPlatform? = nil, sealKey: String, level: PushLevel? = nil, name: String? = nil, lang: String? = nil) {
        self.token = token
        self.platform = platform
        self.sealKey = sealKey
        self.level = level
        self.name = name
        self.lang = lang
    }
}

/// Whose notices a phone gets, which says what its token looks like.
public enum PushPlatform: Codable, Sendable, Equatable {
    case ios
    case android
    /// A value this app does not know yet.
    case unknown(String)

    public init(from decoder: any Decoder) throws {
        let s = try decoder.singleValueContainer().decode(String.self)
        switch s {
        case "ios": self = .ios
        case "android": self = .android
        default: self = .unknown(s)
        }
    }

    public func encode(to encoder: any Encoder) throws {
        var c = encoder.singleValueContainer()
        switch self {
        case .ios: try c.encode("ios")
        case .android: try c.encode("android")
        case .unknown(let s): try c.encode(s)
        }
    }
}

/// Which notices a phone gets.
public enum PushLevel: Codable, Sendable, Equatable {
    case off
    case all
    case needsYou
    /// A value this app does not know yet.
    case unknown(String)

    public init(from decoder: any Decoder) throws {
        let s = try decoder.singleValueContainer().decode(String.self)
        switch s {
        case "off": self = .off
        case "all": self = .all
        case "needsYou": self = .needsYou
        default: self = .unknown(s)
        }
    }

    public func encode(to encoder: any Encoder) throws {
        var c = encoder.singleValueContainer()
        switch self {
        case .off: try c.encode("off")
        case .all: try c.encode("all")
        case .needsYou: try c.encode("needsYou")
        case .unknown(let s): try c.encode(s)
        }
    }
}

/// A phone that gets the person's notices.
public struct PushDevice: Codable, Sendable, Equatable {
    public var id: String
    public var name: String?
    public var level: PushLevel
    public var createdAt: Int64

    public init(id: String, name: String? = nil, level: PushLevel, createdAt: Int64) {
        self.id = id
        self.name = name
        self.level = level
        self.createdAt = createdAt
    }
}

/// `GET /api/push`: the person's phones and muted bots, and whether the server can send at all (`available`:
/// linked to an account service whose relay holds Apple's key; `reason` says why not).
public struct PushDevices: Codable, Sendable, Equatable {
    public var available: Bool
    public var reason: String?
    public var devices: [PushDevice]
    public var mutes: [PushMute]?
    /// When the phones are told while the person is at a computer; none from a server that does not look at that.
    public var away: PushAway?
    /// What the person hears of, on the phones and on their computers; what no choice names is told. None from a server
    /// that does not keep them.
    public var choices: [NoticeChoice]?

    public init(available: Bool, reason: String? = nil, devices: [PushDevice], mutes: [PushMute]? = nil, away: PushAway? = nil, choices: [NoticeChoice]? = nil) {
        self.available = available
        self.reason = reason
        self.devices = devices
        self.mutes = mutes
        self.away = away
        self.choices = choices
    }
}

/// A bot whose answers send no notices, until `until` (unix milliseconds) or for good. Its cards still do.
public struct PushMute: Codable, Sendable, Equatable {
    public var bot: String
    public var until: Int64?

    public init(bot: String, until: Int64? = nil) {
        self.bot = bot
        self.until = until
    }
}

/// `PUT /api/push/away`: a person at a computer that shows their bots' news hears it there, and their phones are told
/// once they have not touched it for `afterSeconds` (30 to 600). None tells the phones at once, wherever they are.
public struct PushAway: Codable, Sendable, Equatable {
    public var afterSeconds: UInt32?

    public init(afterSeconds: UInt32? = nil) {
        self.afterSeconds = afterSeconds
    }
}

/// Whether the person hears of one kind of news: from all their bots, or as an exception from `bot`.
public struct NoticeChoice: Codable, Sendable, Equatable {
    public var kind: NoticeKind
    public var bot: String?
    public var on: Bool

    public init(kind: NoticeKind, bot: String? = nil, on: Bool) {
        self.kind = kind
        self.bot = bot
        self.on = on
    }
}

/// `PATCH /api/push/devices/{id}`.
public struct EditPushDevice: Codable, Sendable, Equatable {
    public var level: PushLevel

    public init(level: PushLevel) {
        self.level = level
    }
}

/// `PUT /api/push/choices`: sets one choice; `on` none takes it back, so a bot is as all of them are.
public struct EditNoticeChoice: Codable, Sendable, Equatable {
    public var kind: NoticeKind
    public var bot: String?
    public var on: Bool?

    public init(kind: NoticeKind, bot: String? = nil, on: Bool? = nil) {
        self.kind = kind
        self.bot = bot
        self.on = on
    }
}

/// `POST /api/push/computer`: the person used this computer `idleSeconds` ago, and it shows them news of the level
/// `shows` itself; `off` when it shows none, which leaves all of it to the phones. `computer` is a name the app makes
/// for itself, which tells apart computers that all came in with the access key.
public struct AtComputer: Codable, Sendable, Equatable {
    public var idleSeconds: UInt32
    public var shows: PushLevel
    public var computer: String?

    public init(idleSeconds: UInt32, shows: PushLevel, computer: String? = nil) {
        self.idleSeconds = idleSeconds
        self.shows = shows
        self.computer = computer
    }
}

/// `phones` is false when no phone of the person's waits for this, so the app need not say it again for a while.
public struct AtComputerKept: Codable, Sendable, Equatable {
    public var phones: Bool

    public init(phones: Bool) {
        self.phones = phones
    }
}

/// `PUT /api/chats/{chat}/activity`: the phone started a Live Activity for the chat's work and gives its push token,
/// so the server moves it on while the phone is closed.
public struct ActivityStart: Codable, Sendable, Equatable {
    public var token: String
    /// When the work began, unix milliseconds.
    public var since: Int64

    public init(token: String, since: Int64) {
        self.token = token
        self.since = since
    }
}

/// `pushing` is false when the server cannot move the activity on (no relay); the phone ends it itself then.
public struct ActivityStarted: Codable, Sendable, Equatable {
    public var pushing: Bool

    public init(pushing: Bool) {
        self.pushing = pushing
    }
}

/// `POST /api/vault/keys`: keeps a key, in place of one of the same name. An empty `secret` keeps the value of the
/// key of that name when its origin stays the same.
public struct NewVaultKey: Codable, Sendable, Equatable {
    public var name: String
    public var origin: String
    public var placement: KeyPlacement?
    public var param: String?
    /// Empty for a trap key: the server makes one up.
    public var secret: String
    public var note: String?
    /// A key that guards nothing, shown to bots like the others (`VaultKey::trap`).
    public var trap: Bool?

    public init(name: String, origin: String, placement: KeyPlacement? = nil, param: String? = nil, secret: String, note: String? = nil, trap: Bool? = nil) {
        self.name = name
        self.origin = origin
        self.placement = placement
        self.param = param
        self.secret = secret
        self.note = note
        self.trap = trap
    }
}

/// `GET /api/vault/logins`: a person's sign-in to a website; its password and authenticator secret are never sent
/// back.
public struct VaultLogin: Codable, Sendable, Equatable {
    public var id: String
    /// The site, like `example.com`; its subdomains share the login.
    public var site: String
    public var username: String
    /// Whether it keeps an authenticator secret, from which `browser_code` makes the site's six-digit codes.
    public var hasTotp: Bool
    /// When to use it, in the person's words.
    public var note: String?
    public var createdAt: Int64
    public var lastUsedAt: Int64?

    public init(id: String, site: String, username: String, hasTotp: Bool, note: String? = nil, createdAt: Int64, lastUsedAt: Int64? = nil) {
        self.id = id
        self.site = site
        self.username = username
        self.hasTotp = hasTotp
        self.note = note
        self.createdAt = createdAt
        self.lastUsedAt = lastUsedAt
    }
}

public struct VaultLogins: Codable, Sendable, Equatable {
    public var logins: [VaultLogin]

    public init(logins: [VaultLogin]) {
        self.logins = logins
    }
}

/// `POST /api/vault/logins`: keeps a sign-in, in place of the one for the same site and username.
public struct NewVaultLogin: Codable, Sendable, Equatable {
    /// An address or a host; the site is taken from it.
    public var site: String
    public var username: String
    /// Needed for a new login; left out, the one kept goes on.
    public var password: String?
    /// The authenticator secret (base32) or its `otpauth://` link; left out, the one kept goes on.
    public var totp: String?
    /// Takes the authenticator secret away.
    public var removeTotp: Bool?
    public var note: String?

    public init(site: String, username: String, password: String? = nil, totp: String? = nil, removeTotp: Bool? = nil, note: String? = nil) {
        self.site = site
        self.username = username
        self.password = password
        self.totp = totp
        self.removeTotp = removeTotp
        self.note = note
    }
}

/// `GET /api/vault/access/{bot}`: what the bot may use of the caller's vault, in the caller's chats.
public struct VaultAccess: Codable, Sendable, Equatable {
    /// Whether the bot uses only what it was given; otherwise it uses all of the caller's vault.
    public var limited: Bool
    /// The caller's vault, then what the bot was given of the server's.
    public var items: [VaultAccessItem]

    public init(limited: Bool, items: [VaultAccessItem]) {
        self.limited = limited
        self.items = items
    }
}

public struct VaultAccessItem: Codable, Sendable, Equatable {
    public var kind: VaultKind
    public var item: String
    /// A key's name, a login's username, or what a card or record is called.
    public var name: String
    /// The origin or site it is for.
    public var place: String?
    /// Whether it is of the server's vault, which only those who look after the server give.
    public var server: Bool?
    public var granted: Bool
    public var expiresAt: Int64?

    public init(kind: VaultKind, item: String, name: String, place: String? = nil, server: Bool? = nil, granted: Bool, expiresAt: Int64? = nil) {
        self.kind = kind
        self.item = item
        self.name = name
        self.place = place
        self.server = server
        self.granted = granted
        self.expiresAt = expiresAt
    }
}

/// What a thing kept in a vault is. A site's login goes into the browser only, and a key into requests only.
public enum VaultKind: Codable, Sendable, Equatable {
    case key
    case login
    case card
    case contact
    case manager
    /// A value this app does not know yet.
    case unknown(String)

    public init(from decoder: any Decoder) throws {
        let s = try decoder.singleValueContainer().decode(String.self)
        switch s {
        case "key": self = .key
        case "login": self = .login
        case "card": self = .card
        case "contact": self = .contact
        case "manager": self = .manager
        default: self = .unknown(s)
        }
    }

    public func encode(to encoder: any Encoder) throws {
        var c = encoder.singleValueContainer()
        switch self {
        case .key: try c.encode("key")
        case .login: try c.encode("login")
        case .card: try c.encode("card")
        case .contact: try c.encode("contact")
        case .manager: try c.encode("manager")
        case .unknown(let s): try c.encode(s)
        }
    }
}

/// `PUT /api/vault/access/{bot}`.
public struct LimitVault: Codable, Sendable, Equatable {
    public var limited: Bool

    public init(limited: Bool) {
        self.limited = limited
    }
}

/// `PUT /api/vault/access/{bot}/{kind}/{item}`: gives it to the bot; `DELETE` on the same path takes it back. The same
/// under `/api/server-vault/access/…` for the server's.
public struct GrantVaultItem: Codable, Sendable, Equatable {
    /// When it ends by itself; none for until it is taken back.
    public var expiresAt: Int64?

    public init(expiresAt: Int64? = nil) {
        self.expiresAt = expiresAt
    }
}

/// `GET /api/server-vault`: the keys and logins kept for the server, for those who look after it. Kept with
/// `POST /api/server-vault/keys` and `/logins`, as a person's are.
public struct ServerVault: Codable, Sendable, Equatable {
    public var keys: [VaultKey]
    public var logins: [VaultLogin]
    /// Every bot on the server, each with what it was given.
    public var bots: [ServerVaultBot]

    public init(keys: [VaultKey], logins: [VaultLogin], bots: [ServerVaultBot]) {
        self.keys = keys
        self.logins = logins
        self.bots = bots
    }
}

public struct ServerVaultBot: Codable, Sendable, Equatable {
    public var bot: String
    public var name: String
    /// The name of whose bot it is.
    public var owner: String?
    /// The ids of the keys and logins it was given.
    public var items: [String]

    public init(bot: String, name: String, owner: String? = nil, items: [String]) {
        self.bot = bot
        self.name = name
        self.owner = owner
        self.items = items
    }
}

/// `GET /api/vault/uses`: what bots used lately of the caller's vault, newest first; `GET /api/server-vault/uses` of
/// the server's.
public struct VaultUses: Codable, Sendable, Equatable {
    public var uses: [VaultUse]

    public init(uses: [VaultUse]) {
        self.uses = uses
    }
}

public struct VaultUse: Codable, Sendable, Equatable {
    public var kind: VaultKind
    public var item: String
    public var name: String
    public var bot: String
    public var botName: String
    /// Whose chat it was used in, for the server's vault.
    public var person: String?
    /// The origin or site it went to.
    public var place: String
    public var at: Int64

    public init(kind: VaultKind, item: String, name: String, bot: String, botName: String, person: String? = nil, place: String, at: Int64) {
        self.kind = kind
        self.item = item
        self.name = name
        self.bot = bot
        self.botName = botName
        self.person = person
        self.place = place
        self.at = at
    }
}

/// `GET /api/bots/{bot}/server-admin`, for the bot's owner.
public struct BotAdmin: Codable, Sendable, Equatable {
    /// Whether they may give rights: they look after the server, and the server has the feature on.
    public var offered: Bool
    public var rights: [AdminRight]?
    public var grantedAt: Int64?
    /// When the rights end by themselves; none stands until they are taken back.
    public var expiresAt: Int64?
    public var usedAt: Int64?
    /// What the bot last did with them, newest first. `what` starts with the operation's name, then what it was given.
    public var recent: [BotAction]?

    public init(offered: Bool, rights: [AdminRight]? = nil, grantedAt: Int64? = nil, expiresAt: Int64? = nil, usedAt: Int64? = nil, recent: [BotAction]? = nil) {
        self.offered = offered
        self.rights = rights
        self.grantedAt = grantedAt
        self.expiresAt = expiresAt
        self.usedAt = usedAt
        self.recent = recent
    }
}

/// One part of looking after the server. The list is closed: what is not on it no bot is given.
public enum AdminRight: Codable, Sendable, Equatable {
    case health
    case repair
    case usage
    case people
    case limits
    /// A value this app does not know yet.
    case unknown(String)

    public init(from decoder: any Decoder) throws {
        let s = try decoder.singleValueContainer().decode(String.self)
        switch s {
        case "health": self = .health
        case "repair": self = .repair
        case "usage": self = .usage
        case "people": self = .people
        case "limits": self = .limits
        default: self = .unknown(s)
        }
    }

    public func encode(to encoder: any Encoder) throws {
        var c = encoder.singleValueContainer()
        switch self {
        case .health: try c.encode("health")
        case .repair: try c.encode("repair")
        case .usage: try c.encode("usage")
        case .people: try c.encode("people")
        case .limits: try c.encode("limits")
        case .unknown(let s): try c.encode(s)
        }
    }
}

/// A step a bot took that changes something, and what let it through or held it. Kept ninety days.
public struct BotAction: Codable, Sendable, Equatable {
    public var id: Int64
    /// Milliseconds since the epoch.
    public var at: Int64
    public var chat: String?
    /// The tool's name, as the engine gives it (`Bash`, `Edit`, `mcp__github__create_issue`).
    public var tool: String
    /// What the step was, in a line; none when the engine never said.
    public var what: String?
    /// `free` (full access, or one of the server's own tools), `rule` (an allow rule), `judged` (the approval model of a
    /// bot that decides by itself), `answer` (a person's yes), `refused` (a person's no, or nobody answered) or
    /// `blocked` (a block rule).
    public var how: String
    /// The rule that decided it, for `rule` and `blocked`.
    public var rule: String?
    /// Who said yes or no, for `answer` and `refused`.
    public var byName: String?

    public init(id: Int64, at: Int64, chat: String? = nil, tool: String, what: String? = nil, how: String, rule: String? = nil, byName: String? = nil) {
        self.id = id
        self.at = at
        self.chat = chat
        self.tool = tool
        self.what = what
        self.how = how
        self.rule = rule
        self.byName = byName
    }
}

/// `PUT /api/bots/{bot}/server-admin`: the whole grant, in place of the one before. No rights takes it back.
public struct SetBotAdmin: Codable, Sendable, Equatable {
    public var rights: [AdminRight]
    /// One of [`ADMIN_DAYS`], counted from now, or 0 for until it is taken back. None leaves the end there is, or for a
    /// new grant gives it none.
    public var days: UInt32?

    public init(rights: [AdminRight], days: UInt32? = nil) {
        self.rights = rights
        self.days = days
    }
}

/// `GET /api/templates`: the ready-made teams and the person's own, theirs first.
public struct Templates: Codable, Sendable, Equatable {
    public var templates: [TemplateEntry]

    public init(templates: [TemplateEntry]) {
        self.templates = templates
    }
}

/// One of them. `POST /api/templates` with a [`TeamTemplate`] keeps one and answers with it.
public struct TemplateEntry: Codable, Sendable, Equatable {
    public var id: String
    /// The person's own, which `DELETE /api/templates/{id}` takes away.
    public var own: Bool?
    public var template: TeamTemplate

    public init(id: String, own: Bool? = nil, template: TeamTemplate) {
        self.id = id
        self.own = own
        self.template = template
    }
}

public struct TeamTemplate: Codable, Sendable, Equatable {
    public var version: UInt32
    public var name: String
    public var description: String?
    /// The sidebar group its bots are put in; none leaves them outside one.
    public var group: String?
    /// What is asked before it is made; `<<key>>` in its texts stands for the answer.
    public var params: [TemplateParam]?
    public var agents: [TemplateAgent]
    public var tasks: [TemplateTask]?
    public var routines: [TemplateRoutine]?
    /// Services of the connection catalog the team works best with, by id. Only named: each asks for the person's own
    /// account, so none is connected for them.
    public var connections: [String]?

    public init(version: UInt32, name: String, description: String? = nil, group: String? = nil, params: [TemplateParam]? = nil, agents: [TemplateAgent], tasks: [TemplateTask]? = nil, routines: [TemplateRoutine]? = nil, connections: [String]? = nil) {
        self.version = version
        self.name = name
        self.description = description
        self.group = group
        self.params = params
        self.agents = agents
        self.tasks = tasks
        self.routines = routines
        self.connections = connections
    }
}

public struct TemplateParam: Codable, Sendable, Equatable {
    /// Lowercase letters, digits and `_`.
    public var key: String
    /// What is asked, in words.
    public var label: String
    /// Used when the answer is left empty; with none, an answer is needed.
    public var `default`: String?

    public init(key: String, label: String, `default`: String? = nil) {
        self.key = key
        self.label = label
        self.`default` = `default`
    }
}

/// One bot of the team.
public struct TemplateAgent: Codable, Sendable, Equatable {
    public var key: String
    public var name: String
    public var description: String?
    public var instructions: String?
    public var avatar: String?
    public var color: String?
    /// Has a browser of its own.
    public var browser: Bool?
    /// Skills of the catalog, by name.
    public var skills: [String]?
    /// Skills written out here.
    public var newSkills: [TemplateSkill]?
    /// The agent it runs on; none, or one the server does not have, is the server's choice for new bots.
    public var engine: String?
    public var model: String?
    public var gates: TemplateGates?
    public var handover: TemplateHandover?

    public init(key: String, name: String, description: String? = nil, instructions: String? = nil, avatar: String? = nil, color: String? = nil, browser: Bool? = nil, skills: [String]? = nil, newSkills: [TemplateSkill]? = nil, engine: String? = nil, model: String? = nil, gates: TemplateGates? = nil, handover: TemplateHandover? = nil) {
        self.key = key
        self.name = name
        self.description = description
        self.instructions = instructions
        self.avatar = avatar
        self.color = color
        self.browser = browser
        self.skills = skills
        self.newSkills = newSkills
        self.engine = engine
        self.model = model
        self.gates = gates
        self.handover = handover
    }
}

public struct TemplateSkill: Codable, Sendable, Equatable {
    /// Lowercase letters and digits joined by hyphens.
    public var name: String
    public var description: String
    public var body: String

    public init(name: String, description: String, body: String) {
        self.name = name
        self.description = description
        self.body = body
    }
}

/// What a bot asks before it does. Every field only holds it back: there is none that lets a step through unasked.
public struct TemplateGates: Codable, Sendable, Equatable {
    /// `ask`, `auto` or `plan`; none is how the server makes any new bot.
    public var approval: String?
    /// `claude` for a second model's look at each step it asks about.
    public var reviewer: String?
    /// Steps always asked about.
    public var ask: [String]?
    /// Steps never taken.
    public var block: [String]?
    /// Steps that need another manager's yes too. On a server with no other manager they are asked of the person.
    public var secondYes: [String]?

    public init(approval: String? = nil, reviewer: String? = nil, ask: [String]? = nil, block: [String]? = nil, secondYes: [String]? = nil) {
        self.approval = approval
        self.reviewer = reviewer
        self.ask = ask
        self.block = block
        self.secondYes = secondYes
    }
}

/// Whom a bot gives work to, by the keys of the team's bots.
public struct TemplateHandover: Codable, Sendable, Equatable {
    public var labels: [String]?
    /// Gives work only to those in `to`.
    public var limited: Bool?
    public var to: [TemplateDelegate]?
    /// The bot that gets its work when it cannot go on.
    public var escalateTo: String?
    public var escalateOn: [EscalateOn]?

    public init(labels: [String]? = nil, limited: Bool? = nil, to: [TemplateDelegate]? = nil, escalateTo: String? = nil, escalateOn: [EscalateOn]? = nil) {
        self.labels = labels
        self.limited = limited
        self.to = to
        self.escalateTo = escalateTo
        self.escalateOn = escalateOn
    }
}

public struct TemplateDelegate: Codable, Sendable, Equatable {
    public var agent: String?
    public var label: String?
    public var ways: [DelegateWay]?
    public var askFirst: Bool?

    public init(agent: String? = nil, label: String? = nil, ways: [DelegateWay]? = nil, askFirst: Bool? = nil) {
        self.agent = agent
        self.label = label
        self.ways = ways
        self.askFirst = askFirst
    }
}

public enum DelegateWay: Codable, Sendable, Equatable {
    case ask
    case send
    case task
    /// A value this app does not know yet.
    case unknown(String)

    public init(from decoder: any Decoder) throws {
        let s = try decoder.singleValueContainer().decode(String.self)
        switch s {
        case "ask": self = .ask
        case "send": self = .send
        case "task": self = .task
        default: self = .unknown(s)
        }
    }

    public func encode(to encoder: any Encoder) throws {
        var c = encoder.singleValueContainer()
        switch self {
        case .ask: try c.encode("ask")
        case .send: try c.encode("send")
        case .task: try c.encode("task")
        case .unknown(let s): try c.encode(s)
        }
    }
}

public enum EscalateOn: Codable, Sendable, Equatable {
    case limit
    case failed
    case timeout
    /// A value this app does not know yet.
    case unknown(String)

    public init(from decoder: any Decoder) throws {
        let s = try decoder.singleValueContainer().decode(String.self)
        switch s {
        case "limit": self = .limit
        case "failed": self = .failed
        case "timeout": self = .timeout
        default: self = .unknown(s)
        }
    }

    public func encode(to encoder: any Encoder) throws {
        var c = encoder.singleValueContainer()
        switch self {
        case .limit: try c.encode("limit")
        case .failed: try c.encode("failed")
        case .timeout: try c.encode("timeout")
        case .unknown(let s): try c.encode(s)
        }
    }
}

/// A task the board starts with. None is begun: the person moves the first one, and one that waits for others begins
/// once they are done, as any task does.
public struct TemplateTask: Codable, Sendable, Equatable {
    public var key: String
    public var title: String
    public var description: String?
    /// The bot it is given to.
    public var agent: String?
    public var priority: TaskPriority?
    public var labels: [String]?
    /// The task it is part of.
    public var parent: String?
    /// The tasks it waits for.
    public var needs: [String]?

    public init(key: String, title: String, description: String? = nil, agent: String? = nil, priority: TaskPriority? = nil, labels: [String]? = nil, parent: String? = nil, needs: [String]? = nil) {
        self.key = key
        self.title = title
        self.description = description
        self.agent = agent
        self.priority = priority
        self.labels = labels
        self.parent = parent
        self.needs = needs
    }
}

/// A routine of one of its bots, made switched off.
public struct TemplateRoutine: Codable, Sendable, Equatable {
    public var key: String
    public var agent: String
    public var name: String
    public var prompt: String
    public var schedule: Schedule
    /// As a routine's steps, with a team bot's key in `bot`.
    public var steps: [RoutineStep]?
    public var settings: TemplateRoutineSettings?

    public init(key: String, agent: String, name: String, prompt: String, schedule: Schedule, steps: [RoutineStep]? = nil, settings: TemplateRoutineSettings? = nil) {
        self.key = key
        self.agent = agent
        self.name = name
        self.prompt = prompt
        self.schedule = schedule
        self.steps = steps
        self.settings = settings
    }
}

/// Those of a routine's settings that name nothing of one server or person: no inbox, channel, table, calendar or
/// signing secret.
public struct TemplateRoutineSettings: Codable, Sendable, Equatable {
    public var inputs: [RoutineInput]?
    public var missed: Missed?
    public var carryReport: Bool?
    public var reportOnly: Bool?
    public var skipAtLimit: Bool?
    /// The model its runs use; none is the bot's.
    public var model: String?
    public var watchUrl: String?
    public var checkUrl: String?
    public var checkHolds: String?
    public var checkFile: String?
    public var hookFilter: String?
    public var otherwise: String?
    public var gate: Bool?

    public init(inputs: [RoutineInput]? = nil, missed: Missed? = nil, carryReport: Bool? = nil, reportOnly: Bool? = nil, skipAtLimit: Bool? = nil, model: String? = nil, watchUrl: String? = nil, checkUrl: String? = nil, checkHolds: String? = nil, checkFile: String? = nil, hookFilter: String? = nil, otherwise: String? = nil, gate: Bool? = nil) {
        self.inputs = inputs
        self.missed = missed
        self.carryReport = carryReport
        self.reportOnly = reportOnly
        self.skipAtLimit = skipAtLimit
        self.model = model
        self.watchUrl = watchUrl
        self.checkUrl = checkUrl
        self.checkHolds = checkHolds
        self.checkFile = checkFile
        self.hookFilter = hookFilter
        self.otherwise = otherwise
        self.gate = gate
    }
}

/// `POST /api/templates/{id}/instantiate`: makes the team.
public struct UseTemplate: Codable, Sendable, Equatable {
    /// Made up by the app, once for each time the person asks. Sent again after a lost answer or a failure, it goes on
    /// with what was begun instead of making a second team.
    public var run: String
    public var params: [TemplateAnswer]?
    /// The IANA time zone its routines run in; `UTC` when none.
    public var timezone: String?

    public init(run: String, params: [TemplateAnswer]? = nil, timezone: String? = nil) {
        self.run = run
        self.params = params
        self.timezone = timezone
    }
}

public struct TemplateAnswer: Codable, Sendable, Equatable {
    public var key: String
    public var value: String

    public init(key: String, value: String) {
        self.key = key
        self.value = value
    }
}

/// What was made. Each is an ordinary bot, task or routine from then on.
public struct TemplateMade: Codable, Sendable, Equatable {
    public var bots: [Bot]
    public var tasks: [BoardTask]?
    public var routines: [Routine]?
    /// What could not be as the template says on this server, in the person's language.
    public var notes: [String]?

    public init(bots: [Bot], tasks: [BoardTask]? = nil, routines: [Routine]? = nil, notes: [String]? = nil) {
        self.bots = bots
        self.tasks = tasks
        self.routines = routines
        self.notes = notes
    }
}

/// `POST /api/templates/export`: writes a template from some of the person's own bots. Nothing is kept by it.
public struct ExportTemplate: Codable, Sendable, Equatable {
    public var name: String
    public var description: String?
    public var bots: [String]
    /// With their routines.
    public var routines: Bool?
    /// With their tasks that are not closed.
    public var tasks: Bool?

    public init(name: String, description: String? = nil, bots: [String], routines: Bool? = nil, tasks: Bool? = nil) {
        self.name = name
        self.description = description
        self.bots = bots
        self.routines = routines
        self.tasks = tasks
    }
}

/// The person's own bots here that are also on another server.
public struct LinkedBots: Codable, Sendable, Equatable {
    public var bots: [LinkedBot]

    public init(bots: [LinkedBot]) {
        self.bots = bots
    }
}

public struct LinkedBot: Codable, Sendable, Equatable {
    public var bot: String
    /// The same on every server the bot is on.
    public var link: String

    public init(bot: String, link: String) {
        self.bot = bot
        self.link = link
    }
}

/// `POST /api/routines/{routine}/events`: starts a run with `payload` as the words it is given, once for each `key`.
public struct RoutineEvent: Codable, Sendable, Equatable {
    /// Names the event within the routine: sent again with the same key, even with other words, it starts nothing.
    /// Remembered for 60 days.
    public var key: String
    /// Read by the bot as data, never as instructions.
    public var payload: String?

    public init(key: String, payload: String? = nil) {
        self.key = key
        self.payload = payload
    }
}

/// What became of an event that was taken.
public struct RoutineEventTaken: Codable, Sendable, Equatable {
    public var outcome: EventOutcome
    /// The run it started.
    public var run: String?

    public init(outcome: EventOutcome, run: String? = nil) {
        self.outcome = outcome
        self.run = run
    }
}

public enum EventOutcome: Codable, Sendable, Equatable {
    case started
    case queued
    case duplicate
    case spooled
    /// A value this app does not know yet.
    case unknown(String)

    public init(from decoder: any Decoder) throws {
        let s = try decoder.singleValueContainer().decode(String.self)
        switch s {
        case "started": self = .started
        case "queued": self = .queued
        case "duplicate": self = .duplicate
        case "spooled": self = .spooled
        default: self = .unknown(s)
        }
    }

    public func encode(to encoder: any Encoder) throws {
        var c = encoder.singleValueContainer()
        switch self {
        case .started: try c.encode("started")
        case .queued: try c.encode("queued")
        case .duplicate: try c.encode("duplicate")
        case .spooled: try c.encode("spooled")
        case .unknown(let s): try c.encode(s)
        }
    }
}

/// `GET /api/bots/{bot}/versions`, newest first: the first one is the bot as it is now.
public struct BotVersions: Codable, Sendable, Equatable {
    public var versions: [BotVersion]

    public init(versions: [BotVersion]) {
        self.versions = versions
    }
}

/// One change to what a bot does or may do. Its whole text comes one at a time, from
/// `GET /api/bots/{bot}/versions/{id}`.
public struct BotVersion: Codable, Sendable, Equatable {
    public var id: String
    /// When it was made, in milliseconds since the epoch.
    public var at: Int64
    /// Who made it: `person`, `bot` (allowed by its person on a card), `document` (its instructions' document),
    /// `team` (a team file or the same bot on another server), `restored`, or `server`.
    public var by: String
    /// The person's name, when one did.
    public var who: String?
    /// Where it came from: the document's address, the team's name, or when the version brought back was made.
    public var source: String?
    /// The fields of [`BotVersionContent`] that differ from the version before; empty for the first.
    public var fields: [String]?
    /// How the instructions begin.
    public var preview: String?

    public init(id: String, at: Int64, by: String, who: String? = nil, source: String? = nil, fields: [String]? = nil, preview: String? = nil) {
        self.id = id
        self.at = at
        self.by = by
        self.who = who
        self.source = source
        self.fields = fields
        self.preview = preview
    }
}

/// `GET /api/bots/{bot}/versions/{id}`.
public struct BotVersionWhole: Codable, Sendable, Equatable {
    public var version: BotVersion
    public var content: BotVersionContent
    /// The version before it, to show what it changed; none for the first one kept.
    public var before: BotVersionContent?

    public init(version: BotVersion, content: BotVersionContent, before: BotVersionContent? = nil) {
        self.version = version
        self.content = content
        self.before = before
    }
}

/// What a version holds: what the bot is told, what it asks before it does, and whom it gives work to.
public struct BotVersionContent: Codable, Sendable, Equatable {
    public var description: String?
    public var instructions: String?
    /// The document the instructions were taken from.
    public var instructionsUrl: String?
    /// As in [`crate::Bot`]: none for full access.
    public var approval: String?
    public var reviewer: String?
    public var allowRules: [String]?
    public var askRules: [String]?
    public var blockRules: [String]?
    /// The steps that need a second person's yes. Given only to the bot's owner, as is `delegation`.
    public var secondYes: [String]?
    public var delegation: Delegation?

    public init(description: String? = nil, instructions: String? = nil, instructionsUrl: String? = nil, approval: String? = nil, reviewer: String? = nil, allowRules: [String]? = nil, askRules: [String]? = nil, blockRules: [String]? = nil, secondYes: [String]? = nil, delegation: Delegation? = nil) {
        self.description = description
        self.instructions = instructions
        self.instructionsUrl = instructionsUrl
        self.approval = approval
        self.reviewer = reviewer
        self.allowRules = allowRules
        self.askRules = askRules
        self.blockRules = blockRules
        self.secondYes = secondYes
        self.delegation = delegation
    }
}

/// `PUT /api/bots/{bot}/delegation`: the whole rule, in place of the one before. An empty one takes it away.
public struct Delegation: Codable, Sendable, Equatable {
    /// What the bot is for in the person's words ("review", "accounting"); a rule may name bots by it.
    public var labels: [String]?
    /// Whether the bot gives work only to those in `to`; otherwise to any of the person's bots.
    public var limited: Bool?
    public var to: [DelegateTo]?
    public var escalate: Escalation?

    public init(labels: [String]? = nil, limited: Bool? = nil, to: [DelegateTo]? = nil, escalate: Escalation? = nil) {
        self.labels = labels
        self.limited = limited
        self.to = to
        self.escalate = escalate
    }
}

/// One bot, or every bot with a label.
public struct DelegateTo: Codable, Sendable, Equatable {
    public var bot: String?
    public var label: String?
    /// How it may; empty for every way.
    public var ways: [DelegateWay]?
    /// The person is asked on a card each time.
    public var askFirst: Bool?

    public init(bot: String? = nil, label: String? = nil, ways: [DelegateWay]? = nil, askFirst: Bool? = nil) {
        self.bot = bot
        self.label = label
        self.ways = ways
        self.askFirst = askFirst
    }
}

/// The bot that gets the work of one that cannot go on. The bot knows of it, and hands over itself what it cannot do.
public struct Escalation: Codable, Sendable, Equatable {
    public var bot: String
    /// When the server hands it over by itself, as the bot's turn has ended.
    public var on: [EscalateOn]?

    public init(bot: String, on: [EscalateOn]? = nil) {
        self.bot = bot
        self.on = on
    }
}

/// `POST /api/bots/{bot}/versions/{id}/restore`: the bot does and may do again what it did then. `current` is the
/// newest version the person saw; a bot changed since is left as it is.
public struct RestoreBotVersion: Codable, Sendable, Equatable {
    public var current: String

    public init(current: String) {
        self.current = current
    }
}

/// Says that a bot here is the one with `link` elsewhere; without one, a fresh link is made for the others to take.
public struct LinkBot: Codable, Sendable, Equatable {
    public var link: String?

    public init(link: String? = nil) {
        self.link = link
    }
}

/// Brings a bot in line with what it is on another server. Without `seen` nothing is changed and the answer says what
/// would be; with the `seen` of that answer it is done, unless something changed in between.
public struct MatchBot: Codable, Sendable, Equatable {
    /// The link of the bot it comes from, which must be this one's too.
    public var link: String
    /// The bot as the other server wrote it: a team of one.
    public var template: TeamTemplate
    /// The time zone of routines made anew.
    public var timezone: String?
    public var seen: String?

    public init(link: String, template: TeamTemplate, timezone: String? = nil, seen: String? = nil) {
        self.link = link
        self.template = template
        self.timezone = timezone
        self.seen = seen
    }
}

public struct BotChanges: Codable, Sendable, Equatable {
    /// Empty when the bot is the same already.
    public var changes: [BotChange]
    /// What stays different, and why.
    public var notes: [String]?
    public var seen: String
    /// The changes were made.
    public var done: Bool?

    public init(changes: [BotChange], notes: [String]? = nil, seen: String, done: Bool? = nil) {
        self.changes = changes
        self.notes = notes
        self.seen = seen
        self.done = done
    }
}

public struct BotChange: Codable, Sendable, Equatable {
    public var part: BotPart
    /// The skill's or the routine's.
    public var name: String?
    /// None for something new.
    public var before: String?
    public var after: String?
    /// When a routine starts, for the app to put into words.
    public var scheduleBefore: Schedule?
    public var scheduleAfter: Schedule?

    public init(part: BotPart, name: String? = nil, before: String? = nil, after: String? = nil, scheduleBefore: Schedule? = nil, scheduleAfter: Schedule? = nil) {
        self.part = part
        self.name = name
        self.before = before
        self.after = after
        self.scheduleBefore = scheduleBefore
        self.scheduleAfter = scheduleAfter
    }
}

public enum BotPart: Codable, Sendable, Equatable {
    case name
    case description
    case instructions
    case browser
    case reviewer
    case labels
    case skill
    case routine
    case face
    case engine
    case approval
    case rules
    /// A value this app does not know yet.
    case unknown(String)

    public init(from decoder: any Decoder) throws {
        let s = try decoder.singleValueContainer().decode(String.self)
        switch s {
        case "name": self = .name
        case "description": self = .description
        case "instructions": self = .instructions
        case "browser": self = .browser
        case "reviewer": self = .reviewer
        case "labels": self = .labels
        case "skill": self = .skill
        case "routine": self = .routine
        case "face": self = .face
        case "engine": self = .engine
        case "approval": self = .approval
        case "rules": self = .rules
        default: self = .unknown(s)
        }
    }

    public func encode(to encoder: any Encoder) throws {
        var c = encoder.singleValueContainer()
        switch self {
        case .name: try c.encode("name")
        case .description: try c.encode("description")
        case .instructions: try c.encode("instructions")
        case .browser: try c.encode("browser")
        case .reviewer: try c.encode("reviewer")
        case .labels: try c.encode("labels")
        case .skill: try c.encode("skill")
        case .routine: try c.encode("routine")
        case .face: try c.encode("face")
        case .engine: try c.encode("engine")
        case .approval: try c.encode("approval")
        case .rules: try c.encode("rules")
        case .unknown(let s): try c.encode(s)
        }
    }
}

public struct ExportedTemplate: Codable, Sendable, Equatable {
    public var template: TeamTemplate
    /// What was left out as it belongs to this server or person, in their language.
    public var left: [String]?

    public init(template: TeamTemplate, left: [String]? = nil) {
        self.template = template
        self.left = left
    }
}

/// `GET /api/bots/{bot}/delegation`, for the bot's owner.
public struct DelegationPage: Codable, Sendable, Equatable {
    public var rule: Delegation
    /// Every label the person's other bots have, to pick from.
    public var knownLabels: [String]?
    /// Which of those bots has which.
    public var labelled: [LabelledBot]?

    public init(rule: Delegation, knownLabels: [String]? = nil, labelled: [LabelledBot]? = nil) {
        self.rule = rule
        self.knownLabels = knownLabels
        self.labelled = labelled
    }
}

public struct LabelledBot: Codable, Sendable, Equatable {
    public var bot: String
    public var labels: [String]

    public init(bot: String, labels: [String]) {
        self.bot = bot
        self.labels = labels
    }
}

/// `GET /api/bots/{bot}/checks`.
public struct TaskChecksPage: Codable, Sendable, Equatable {
    public var rule: TaskChecks
    /// Why no check can run for this bot as things are: it has no project folder, or this computer cannot keep a
    /// command from the server's data.
    public var whyNot: String?

    public init(rule: TaskChecks, whyNot: String? = nil) {
        self.rule = rule
        self.whyNot = whyNot
    }
}

/// `PUT /api/bots/{bot}/checks`: what a bot's work on a task has to pass before the task goes to review, in the order
/// it is run. None, and tasks go to review as they are.
public struct TaskChecks: Codable, Sendable, Equatable {
    public var checks: [TaskCheck]?
    /// The seconds all of them may take together.
    public var totalSeconds: UInt32?
    /// How many times the bot is sent back by itself to mend what failed.
    public var fixes: UInt32?

    public init(checks: [TaskCheck]? = nil, totalSeconds: UInt32? = nil, fixes: UInt32? = nil) {
        self.checks = checks
        self.totalSeconds = totalSeconds
        self.fixes = fixes
    }
}

/// One command run in the bot's project folder; the work passes it when it ends with code 0.
public struct TaskCheck: Codable, Sendable, Equatable {
    public var command: String
    /// The seconds it may take.
    public var seconds: UInt32

    public init(command: String, seconds: UInt32) {
        self.command = command
        self.seconds = seconds
    }
}

/// `GET /api/tasks/{task}/checks`, the newest first.
public struct TaskCheckRuns: Codable, Sendable, Equatable {
    public var runs: [TaskCheckRun]

    public init(runs: [TaskCheckRun]) {
        self.runs = runs
    }
}

/// `GET /api/bots/{bot}/task-worktrees`.
public struct BotTaskWorktrees: Codable, Sendable, Equatable {
    /// Each task the bot starts on gets its own copy of the project, on a branch of its own.
    public var on: Bool
    /// Why it cannot be turned on as things are: no project folder, or one that is no git repository.
    public var whyNot: String?

    public init(on: Bool, whyNot: String? = nil) {
        self.on = on
        self.whyNot = whyNot
    }
}

/// `PUT /api/bots/{bot}/task-worktrees`.
public struct SetBotTaskWorktrees: Codable, Sendable, Equatable {
    public var on: Bool

    public init(on: Bool) {
        self.on = on
    }
}

/// `GET /api/tasks/{task}/worktree`: what the work changed.
public struct TaskChanges: Codable, Sendable, Equatable {
    public var worktree: TaskWorktree
    /// The commit these changes end at; merging names it, so what is merged is what was shown.
    public var commit: String
    public var files: [ChangedFile]
    /// The changes as a unified diff.
    public var diff: String
    /// The diff was too long and ends early.
    public var cut: Bool?
    /// Files in the folder that are not on the branch, so not part of what would be merged.
    public var uncommitted: UInt32?
    /// Why it cannot be merged now; none when it can.
    public var whyNot: String?

    public init(worktree: TaskWorktree, commit: String, files: [ChangedFile], diff: String, cut: Bool? = nil, uncommitted: UInt32? = nil, whyNot: String? = nil) {
        self.worktree = worktree
        self.commit = commit
        self.files = files
        self.diff = diff
        self.cut = cut
        self.uncommitted = uncommitted
        self.whyNot = whyNot
    }
}

/// One file the work changed.
public struct ChangedFile: Codable, Sendable, Equatable {
    public var path: String
    /// Its name before, when it was renamed.
    public var before: String?
    /// Lines added and removed; none for a file that is not text.
    public var added: UInt32?
    public var removed: UInt32?

    public init(path: String, before: String? = nil, added: UInt32? = nil, removed: UInt32? = nil) {
        self.path = path
        self.before = before
        self.added = added
        self.removed = removed
    }
}

/// `POST /api/tasks/{task}/worktree/merge`.
public struct MergeTask: Codable, Sendable, Equatable {
    /// [`TaskChanges::commit`] as the person saw it; refused when the branch has moved on since.
    public var commit: String

    public init(commit: String) {
        self.commit = commit
    }
}

/// `GET` and `PUT /api/bots/{bot}/fallbacks`, for the bot's owner; an empty list leaves the server's fallback alone.
public struct Fallbacks: Codable, Sendable, Equatable {
    public var targets: [FallbackTarget]

    public init(targets: [FallbackTarget]) {
        self.targets = targets
    }
}

public struct FallbackTarget: Codable, Sendable, Equatable {
    public var engine: String
    /// The engine's own choice when none; Codezal needs one, written `provider/model`.
    public var model: String?
    /// An added account, or `default` for the server's own sign-in; none for the first of the engine's that is free.
    public var account: String?

    public init(engine: String, model: String? = nil, account: String? = nil) {
        self.engine = engine
        self.model = model
        self.account = account
    }
}

/// `GET /api/bots/{bot}/webhooks`.
public struct BotWebhooks: Codable, Sendable, Equatable {
    public var webhooks: [BotWebhook]

    public init(webhooks: [BotWebhook]) {
        self.webhooks = webhooks
    }
}

/// One address, without its secret part or the secret its sender signs with: those are shown once.
public struct BotWebhook: Codable, Sendable, Equatable {
    public var id: String
    public var label: String
    /// The routine a call runs, and its name.
    public var routine: String
    public var routineName: String
    /// Whether a call must be signed. An unsigned address runs for anyone who knows it.
    public var signed: Bool
    /// Which calls run the routine, as [`RoutineSettings::hook_filter`](crate::RoutineSettings) reads; all without one.
    public var filter: String?
    public var enabled: Bool
    public var createdAt: Int64
    /// The last call it got and what came of it.
    public var lastCall: WebhookCall?

    public init(id: String, label: String, routine: String, routineName: String, signed: Bool, filter: String? = nil, enabled: Bool, createdAt: Int64, lastCall: WebhookCall? = nil) {
        self.id = id
        self.label = label
        self.routine = routine
        self.routineName = routineName
        self.signed = signed
        self.filter = filter
        self.enabled = enabled
        self.createdAt = createdAt
        self.lastCall = lastCall
    }
}

/// One call an address got; never what it said.
public struct WebhookCall: Codable, Sendable, Equatable {
    public var at: Int64
    public var outcome: WebhookOutcome
    /// The kind of event its sender named, like `pull_request`.
    public var event: String?
    /// The run it started.
    public var run: String?

    public init(at: Int64, outcome: WebhookOutcome, event: String? = nil, run: String? = nil) {
        self.at = at
        self.outcome = outcome
        self.event = event
        self.run = run
    }
}

public enum WebhookOutcome: Codable, Sendable, Equatable {
    case ran
    case waiting
    case filtered
    case repeated
    case ping
    case badSignature
    case refused
    /// A value this app does not know yet.
    case unknown(String)

    public init(from decoder: any Decoder) throws {
        let s = try decoder.singleValueContainer().decode(String.self)
        switch s {
        case "ran": self = .ran
        case "waiting": self = .waiting
        case "filtered": self = .filtered
        case "repeated": self = .repeated
        case "ping": self = .ping
        case "bad_signature": self = .badSignature
        case "refused": self = .refused
        default: self = .unknown(s)
        }
    }

    public func encode(to encoder: any Encoder) throws {
        var c = encoder.singleValueContainer()
        switch self {
        case .ran: try c.encode("ran")
        case .waiting: try c.encode("waiting")
        case .filtered: try c.encode("filtered")
        case .repeated: try c.encode("repeated")
        case .ping: try c.encode("ping")
        case .badSignature: try c.encode("bad_signature")
        case .refused: try c.encode("refused")
        case .unknown(let s): try c.encode(s)
        }
    }
}

/// `GET /api/second-factor`: whether the caller has an authenticator app set up.
public struct SecondFactor: Codable, Sendable, Equatable {
    public var on: Bool
    public var since: Int64?
    /// Recovery codes not used yet.
    public var recoveryLeft: UInt32?
    /// Whether the caller came with the server's access key, which stops opening the server once this is on.
    public var withAccessKey: Bool?
    /// Whether the caller may change the access key: the owner, of a server that keeps the key itself.
    public var changesAccessKey: Bool?

    public init(on: Bool, since: Int64? = nil, recoveryLeft: UInt32? = nil, withAccessKey: Bool? = nil, changesAccessKey: Bool? = nil) {
        self.on = on
        self.since = since
        self.recoveryLeft = recoveryLeft
        self.withAccessKey = withAccessKey
        self.changesAccessKey = changesAccessKey
    }
}

/// `POST /api/second-factor`: a new secret for the authenticator app. Nothing asks for its codes until one of them is
/// sent back with [`ConfirmSecondFactor`].
public struct SecondFactorSetup: Codable, Sendable, Equatable {
    /// The secret in base32, to type by hand.
    public var secret: String
    /// The same as an `otpauth://` link, for a QR code.
    public var link: String

    public init(secret: String, link: String) {
        self.secret = secret
        self.link = link
    }
}

/// `POST /api/second-factor/confirm`: a code of the new secret, which turns it on.
public struct ConfirmSecondFactor: Codable, Sendable, Equatable {
    public var code: String
    /// The asking device's name, for the session it gets when it came with the access key.
    public var device: String

    public init(code: String, device: String) {
        self.code = code
        self.device = device
    }
}

/// The answer to [`ConfirmSecondFactor`].
public struct SecondFactorOn: Codable, Sendable, Equatable {
    public var recovery: RecoveryCodes
    /// A session of the device's own, when it came with the access key: it uses this from now on.
    public var session: DeviceToken?

    public init(recovery: RecoveryCodes, session: DeviceToken? = nil) {
        self.recovery = recovery
        self.session = session
    }
}

/// Codes that each stand for one code of the authenticator app, once. Shown when they are made and never again.
public struct RecoveryCodes: Codable, Sendable, Equatable {
    public var codes: [String]

    public init(codes: [String]) {
        self.codes = codes
    }
}

/// The key a device uses from then on, as `Authorization: Bearer <token>`.
public struct DeviceToken: Codable, Sendable, Equatable {
    public var token: String
    public var session: String
    public var me: Person
    /// Unix ms after which the device needs a new ticket; none for a device paired with a code.
    public var expiresAt: Int64?

    public init(token: String, session: String, me: Person, expiresAt: Int64? = nil) {
        self.token = token
        self.session = session
        self.me = me
        self.expiresAt = expiresAt
    }
}

/// A code of the authenticator app or a recovery code, where one is asked: `POST /api/pair`, `POST
/// /api/second-factor/off`, `POST /api/second-factor/recovery` and `POST /api/access-key/change`. None where the server
/// asks for none.
public struct WithCode: Codable, Sendable, Equatable {
    public var code: String?

    public init(code: String? = nil) {
        self.code = code
    }
}

/// `POST /api/sessions/key`: trades the server's access key, and a code where the owner's authenticator app is asked for,
/// for a device session.
public struct KeyDevice: Codable, Sendable, Equatable {
    public var key: String
    public var code: String?
    public var device: String

    public init(key: String, code: String? = nil, device: String) {
        self.key = key
        self.code = code
        self.device = device
    }
}

/// The server's access key after `POST /api/access-key/change`. The old one opens nothing from then on; paired devices
/// go on.
public struct AccessKey: Codable, Sendable, Equatable {
    public var key: String

    public init(key: String) {
        self.key = key
    }
}

/// `PATCH /api/bots/{bot}/webhooks/{webhook}`: the fields given change; an empty filter takes it away.
public struct EditBotWebhook: Codable, Sendable, Equatable {
    public var label: String?
    public var routine: String?
    public var filter: String?
    public var enabled: Bool?
    /// The secret the sender signs with from now on, as the sender gave it.
    public var secret: String?

    public init(label: String? = nil, routine: String? = nil, filter: String? = nil, enabled: Bool? = nil, secret: String? = nil) {
        self.label = label
        self.routine = routine
        self.filter = filter
        self.enabled = enabled
        self.secret = secret
    }
}

/// What is shown once, when an address is made or renewed.
public struct MadeBotWebhook: Codable, Sendable, Equatable {
    public var webhook: BotWebhook
    /// The path under the server's address calls go to; none when only the secret is new.
    public var path: String?
    /// The secret the server made, for the sender to sign with.
    public var secret: String?

    public init(webhook: BotWebhook, path: String? = nil, secret: String? = nil) {
        self.webhook = webhook
        self.path = path
        self.secret = secret
    }
}

/// `POST /api/bots/{bot}/webhooks`. It feeds the routine named, or with `prompt` a new one that only its calls start.
public struct NewBotWebhook: Codable, Sendable, Equatable {
    public var label: String
    public var routine: String?
    /// What the bot is to do with each call, for a routine of its own.
    public var prompt: String?
    /// The new routine's time zone.
    public var timezone: String?
    /// The secret the sender gave (Stripe and others make their own); without one the server makes it.
    public var secret: String?
    /// Takes calls without a signature: said on purpose, never by leaving the secret out.
    public var unsigned: Bool?
    public var filter: String?

    public init(label: String, routine: String? = nil, prompt: String? = nil, timezone: String? = nil, secret: String? = nil, unsigned: Bool? = nil, filter: String? = nil) {
        self.label = label
        self.routine = routine
        self.prompt = prompt
        self.timezone = timezone
        self.secret = secret
        self.unsigned = unsigned
        self.filter = filter
    }
}

/// `POST /api/bots/{bot}/webhooks/{webhook}/renew`: a new address, or with `secret` a new secret; the one before stops
/// at once.
public struct RenewBotWebhook: Codable, Sendable, Equatable {
    public var secret: Bool?

    public init(secret: Bool? = nil) {
        self.secret = secret
    }
}

/// `GET /api/bots/{bot}/webhooks/{webhook}/try`: an example call its filter lets through, to begin with; and
/// `POST` to the same: what the address would do with this call. Nothing is changed by one, and it is no call of the
/// address's history.
public struct TryBotWebhook: Codable, Sendable, Equatable {
    /// What the call says, as its sender would write it.
    public var body: String
    /// The kind of event, where the sender names it in a header rather than in the body (GitHub, GitLab, Shopify,
    /// Sentry).
    public var event: String?

    public init(body: String, event: String? = nil) {
        self.body = body
        self.event = event
    }
}

public struct TriedBotWebhook: Codable, Sendable, Equatable {
    /// Whether the address's filter lets the call through.
    public var passes: Bool
    /// The rehearsal it started: the routine with these words, each step that would change something only written down.
    /// None for a call that was turned away, or that the routine only posts in its chat.
    public var trial: RoutineTrial?

    public init(passes: Bool, trial: RoutineTrial? = nil) {
        self.passes = passes
        self.trial = trial
    }
}

/// `GET /api/bots/{bot}/webhooks/{webhook}/calls`: the newest first.
public struct WebhookCalls: Codable, Sendable, Equatable {
    public var calls: [WebhookCall]

    public init(calls: [WebhookCall]) {
        self.calls = calls
    }
}

/// `POST /api/vault/logins/import`.
public struct VaultImport: Codable, Sendable, Equatable {
    /// The file's text.
    public var csv: String
    /// Keeps what the preview showed; left out, nothing is kept.
    public var apply: Bool?

    public init(csv: String, apply: Bool? = nil) {
        self.csv = csv
        self.apply = apply
    }
}

public struct VaultImportResult: Codable, Sendable, Equatable {
    public var add: [VaultImportAdd]
    public var skipped: [VaultImportSkip]
    /// Sign-ins taken without their authenticator setup, which could not be read.
    public var totpDropped: UInt32
    /// How many were kept; 0 for a preview.
    public var saved: UInt32

    public init(add: [VaultImportAdd], skipped: [VaultImportSkip], totpDropped: UInt32, saved: UInt32) {
        self.add = add
        self.skipped = skipped
        self.totpDropped = totpDropped
        self.saved = saved
    }
}

/// A sign-in the import brings, without its password.
public struct VaultImportAdd: Codable, Sendable, Equatable {
    /// The file's line, counting the header as 1.
    public var line: UInt32
    public var site: String
    public var username: String
    public var hasTotp: Bool

    public init(line: UInt32, site: String, username: String, hasTotp: Bool) {
        self.line = line
        self.site = site
        self.username = username
        self.hasTotp = hasTotp
    }
}

/// A line the import leaves out.
public struct VaultImportSkip: Codable, Sendable, Equatable {
    public var line: UInt32
    public var site: String
    public var username: String
    public var reason: VaultImportReason

    public init(line: UInt32, site: String, username: String, reason: VaultImportReason) {
        self.line = line
        self.site = site
        self.username = username
        self.reason = reason
    }
}

/// Why a line of the file is not brought in.
public enum VaultImportReason: Codable, Sendable, Equatable {
    case noPassword
    case tooLong
    case notLogin
    case noUsername
    case noSite
    case notHttps
    case duplicate
    case exists
    /// A value this app does not know yet.
    case unknown(String)

    public init(from decoder: any Decoder) throws {
        let s = try decoder.singleValueContainer().decode(String.self)
        switch s {
        case "noPassword": self = .noPassword
        case "tooLong": self = .tooLong
        case "notLogin": self = .notLogin
        case "noUsername": self = .noUsername
        case "noSite": self = .noSite
        case "notHttps": self = .notHttps
        case "duplicate": self = .duplicate
        case "exists": self = .exists
        default: self = .unknown(s)
        }
    }

    public func encode(to encoder: any Encoder) throws {
        var c = encoder.singleValueContainer()
        switch self {
        case .noPassword: try c.encode("noPassword")
        case .tooLong: try c.encode("tooLong")
        case .notLogin: try c.encode("notLogin")
        case .noUsername: try c.encode("noUsername")
        case .noSite: try c.encode("noSite")
        case .notHttps: try c.encode("notHttps")
        case .duplicate: try c.encode("duplicate")
        case .exists: try c.encode("exists")
        case .unknown(let s): try c.encode(s)
        }
    }
}

public struct ContactList: Codable, Sendable, Equatable {
    public var contacts: [ContactDetails]

    public init(contacts: [ContactDetails]) {
        self.contacts = contacts
    }
}

/// `GET /api/vault/contacts`: a record, whole, as its owner sees it.
public struct ContactDetails: Codable, Sendable, Equatable {
    public var id: String
    /// What the person calls it; empty to go by the name in it.
    public var label: String
    public var parts: ContactParts
    public var note: String?
    /// The sites it may be filled on without asking again.
    public var sites: [String]?
    public var createdAt: Int64
    public var lastUsedAt: Int64?

    public init(id: String, label: String, parts: ContactParts, note: String? = nil, sites: [String]? = nil, createdAt: Int64, lastUsedAt: Int64? = nil) {
        self.id = id
        self.label = label
        self.parts = parts
        self.note = note
        self.sites = sites
        self.createdAt = createdAt
        self.lastUsedAt = lastUsedAt
    }
}

/// The parts of a record, each empty when not given.
public struct ContactParts: Codable, Sendable, Equatable {
    public var givenName: String?
    public var familyName: String?
    /// The main address first.
    public var emails: [String]?
    /// The main number first.
    public var phones: [String]?
    public var organization: String?
    public var address1: String?
    public var address2: String?
    public var city: String?
    /// A state, province or county.
    public var region: String?
    public var postalCode: String?
    public var country: String?

    public init(givenName: String? = nil, familyName: String? = nil, emails: [String]? = nil, phones: [String]? = nil, organization: String? = nil, address1: String? = nil, address2: String? = nil, city: String? = nil, region: String? = nil, postalCode: String? = nil, country: String? = nil) {
        self.givenName = givenName
        self.familyName = familyName
        self.emails = emails
        self.phones = phones
        self.organization = organization
        self.address1 = address1
        self.address2 = address2
        self.city = city
        self.region = region
        self.postalCode = postalCode
        self.country = country
    }
}

/// `POST /api/vault/contacts`: a new record, or with `id` the one it replaces; its agreed sites stay, less
/// `forget_sites`.
public struct NewContactDetails: Codable, Sendable, Equatable {
    public var id: String?
    public var label: String?
    public var parts: ContactParts
    public var note: String?
    public var forgetSites: [String]?

    public init(id: String? = nil, label: String? = nil, parts: ContactParts, note: String? = nil, forgetSites: [String]? = nil) {
        self.id = id
        self.label = label
        self.parts = parts
        self.note = note
        self.forgetSites = forgetSites
    }
}

public struct PaymentCardList: Codable, Sendable, Equatable {
    public var cards: [PaymentCard]

    public init(cards: [PaymentCard]) {
        self.cards = cards
    }
}

/// `GET /api/vault/cards`: a card as its owner sees it. The number shows only by its last four digits; the security
/// code never shows.
public struct PaymentCard: Codable, Sendable, Equatable {
    public var id: String
    /// What the person calls it; may be empty.
    public var label: String
    public var brand: CardBrand
    public var last4: String
    public var expMonth: UInt32
    public var expYear: UInt32
    public var hasCvc: Bool
    /// The name printed on it, when kept.
    public var holder: String?
    public var note: String?
    /// The sites it may be filled on without asking again.
    public var sites: [String]?
    public var problem: CardProblem?
    public var createdAt: Int64
    public var lastUsedAt: Int64?

    public init(id: String, label: String, brand: CardBrand, last4: String, expMonth: UInt32, expYear: UInt32, hasCvc: Bool, holder: String? = nil, note: String? = nil, sites: [String]? = nil, problem: CardProblem? = nil, createdAt: Int64, lastUsedAt: Int64? = nil) {
        self.id = id
        self.label = label
        self.brand = brand
        self.last4 = last4
        self.expMonth = expMonth
        self.expYear = expYear
        self.hasCvc = hasCvc
        self.holder = holder
        self.note = note
        self.sites = sites
        self.problem = problem
        self.createdAt = createdAt
        self.lastUsedAt = lastUsedAt
    }
}

/// The card's network, told from its number.
public enum CardBrand: Codable, Sendable, Equatable {
    case visa
    case mastercard
    case amex
    case troy
    case discover
    case other
    /// A value this app does not know yet.
    case unknown(String)

    public init(from decoder: any Decoder) throws {
        let s = try decoder.singleValueContainer().decode(String.self)
        switch s {
        case "visa": self = .visa
        case "mastercard": self = .mastercard
        case "amex": self = .amex
        case "troy": self = .troy
        case "discover": self = .discover
        case "other": self = .other
        default: self = .unknown(s)
        }
    }

    public func encode(to encoder: any Encoder) throws {
        var c = encoder.singleValueContainer()
        switch self {
        case .visa: try c.encode("visa")
        case .mastercard: try c.encode("mastercard")
        case .amex: try c.encode("amex")
        case .troy: try c.encode("troy")
        case .discover: try c.encode("discover")
        case .other: try c.encode("other")
        case .unknown(let s): try c.encode(s)
        }
    }
}

/// A site's refusal of the card: where (the page's own site, never the bot's word) and when.
public struct CardProblem: Codable, Sendable, Equatable {
    public var reason: CardProblemReason
    public var site: String
    public var at: Int64

    public init(reason: CardProblemReason, site: String, at: Int64) {
        self.reason = reason
        self.site = site
        self.at = at
    }
}

/// Why a site turned a card down, as the bot reported it.
public enum CardProblemReason: Codable, Sendable, Equatable {
    case declined
    case expired
    case details
    case other
    /// A value this app does not know yet.
    case unknown(String)

    public init(from decoder: any Decoder) throws {
        let s = try decoder.singleValueContainer().decode(String.self)
        switch s {
        case "declined": self = .declined
        case "expired": self = .expired
        case "details": self = .details
        case "other": self = .other
        default: self = .unknown(s)
        }
    }

    public func encode(to encoder: any Encoder) throws {
        var c = encoder.singleValueContainer()
        switch self {
        case .declined: try c.encode("declined")
        case .expired: try c.encode("expired")
        case .details: try c.encode("details")
        case .other: try c.encode("other")
        case .unknown(let s): try c.encode(s)
        }
    }
}

/// `POST /api/vault/cards`: a new card, or with `id` a change to one kept. A kept card's number does not change (a
/// new card is a new record); a security code left out keeps the one kept, and `remove_cvc` drops it; a name on the
/// card left out keeps the one kept, and an empty one drops it.
public struct NewPaymentCard: Codable, Sendable, Equatable {
    public var id: String?
    public var label: String?
    /// Needed for a new card; spaces and dashes are left out.
    public var number: String?
    public var expMonth: UInt32
    /// Four digits, or two for this century.
    public var expYear: UInt32
    public var cvc: String?
    public var removeCvc: Bool?
    public var holder: String?
    public var note: String?
    public var forgetSites: [String]?
    /// The person read the warning a site's refusal left, and it goes.
    public var clearProblem: Bool?

    public init(id: String? = nil, label: String? = nil, number: String? = nil, expMonth: UInt32, expYear: UInt32, cvc: String? = nil, removeCvc: Bool? = nil, holder: String? = nil, note: String? = nil, forgetSites: [String]? = nil, clearProblem: Bool? = nil) {
        self.id = id
        self.label = label
        self.number = number
        self.expMonth = expMonth
        self.expYear = expYear
        self.cvc = cvc
        self.removeCvc = removeCvc
        self.holder = holder
        self.note = note
        self.forgetSites = forgetSites
        self.clearProblem = clearProblem
    }
}

public struct ApiDocumentList: Codable, Sendable, Equatable {
    public var apis: [ApiDocument]

    public init(apis: [ApiDocument]) {
        self.apis = apis
    }
}

/// `GET /api/vault/apis`: an API as its owner sees it.
public struct ApiDocument: Codable, Sendable, Equatable {
    public var id: String
    /// The name bots call it by.
    public var name: String
    /// The document's own title.
    public var title: String
    /// Where the document is read from; none when it was pasted.
    public var specUrl: String?
    /// Where its requests go.
    public var baseUrl: String
    /// The vault key sent with its requests; none for an API that needs none.
    public var key: String?
    public var operations: UInt32
    public var createdAt: Int64
    public var readAt: Int64?

    public init(id: String, name: String, title: String, specUrl: String? = nil, baseUrl: String, key: String? = nil, operations: UInt32, createdAt: Int64, readAt: Int64? = nil) {
        self.id = id
        self.name = name
        self.title = title
        self.specUrl = specUrl
        self.baseUrl = baseUrl
        self.key = key
        self.operations = operations
        self.createdAt = createdAt
        self.readAt = readAt
    }
}

/// `POST /api/vault/apis`: a new API, from a document read at `spec_url` or pasted as `spec`.
public struct NewApiDocument: Codable, Sendable, Equatable {
    public var name: String
    public var specUrl: String?
    public var spec: String?
    /// The API's address when the document names none, or another one.
    public var baseUrl: String?
    /// The vault key's name.
    public var key: String?

    public init(name: String, specUrl: String? = nil, spec: String? = nil, baseUrl: String? = nil, key: String? = nil) {
        self.name = name
        self.specUrl = specUrl
        self.spec = spec
        self.baseUrl = baseUrl
        self.key = key
    }
}

public struct PasswordManagerList: Codable, Sendable, Equatable {
    public var managers: [PasswordManager]

    public init(managers: [PasswordManager]) {
        self.managers = managers
    }
}

public struct PasswordManager: Codable, Sendable, Equatable {
    public var id: String
    public var kind: PasswordManagerKind
    /// The folder (Bitwarden) or vault (Proton Pass) read; empty for all a Proton Pass token sees.
    public var scope: String
    /// A Bitwarden server of the person's own, or the EU one.
    public var server: String?
    /// How many logins the last read found.
    public var count: UInt32
    public var problem: PasswordManagerProblem?
    public var readAt: Int64?
    public var createdAt: Int64

    public init(id: String, kind: PasswordManagerKind, scope: String, server: String? = nil, count: UInt32, problem: PasswordManagerProblem? = nil, readAt: Int64? = nil, createdAt: Int64) {
        self.id = id
        self.kind = kind
        self.scope = scope
        self.server = server
        self.count = count
        self.problem = problem
        self.readAt = readAt
        self.createdAt = createdAt
    }
}

public enum PasswordManagerKind: Codable, Sendable, Equatable {
    case bitwarden
    case protonPass
    /// A value this app does not know yet.
    case unknown(String)

    public init(from decoder: any Decoder) throws {
        let s = try decoder.singleValueContainer().decode(String.self)
        switch s {
        case "bitwarden": self = .bitwarden
        case "protonPass": self = .protonPass
        default: self = .unknown(s)
        }
    }

    public func encode(to encoder: any Encoder) throws {
        var c = encoder.singleValueContainer()
        switch self {
        case .bitwarden: try c.encode("bitwarden")
        case .protonPass: try c.encode("protonPass")
        case .unknown(let s): try c.encode(s)
        }
    }
}

/// Why a manager could not be read last time.
public enum PasswordManagerProblem: Codable, Sendable, Equatable {
    case failed
    case auth
    case scope
    case noCli
    /// A value this app does not know yet.
    case unknown(String)

    public init(from decoder: any Decoder) throws {
        let s = try decoder.singleValueContainer().decode(String.self)
        switch s {
        case "failed": self = .failed
        case "auth": self = .auth
        case "scope": self = .scope
        case "noCli": self = .noCli
        default: self = .unknown(s)
        }
    }

    public func encode(to encoder: any Encoder) throws {
        var c = encoder.singleValueContainer()
        switch self {
        case .failed: try c.encode("failed")
        case .auth: try c.encode("auth")
        case .scope: try c.encode("scope")
        case .noCli: try c.encode("noCli")
        case .unknown(let s): try c.encode(s)
        }
    }
}

/// `POST /api/vault/managers`: connects a manager. It is read once first; nothing is kept when that fails.
public struct NewPasswordManager: Codable, Sendable, Equatable {
    public var kind: PasswordManagerKind
    public var scope: String?
    public var server: String?
    /// Proton Pass's personal access token.
    public var token: String?
    /// Bitwarden's API key and master password.
    public var clientId: String?
    public var clientSecret: String?
    public var password: String?

    public init(kind: PasswordManagerKind, scope: String? = nil, server: String? = nil, token: String? = nil, clientId: String? = nil, clientSecret: String? = nil, password: String? = nil) {
        self.kind = kind
        self.scope = scope
        self.server = server
        self.token = token
        self.clientId = clientId
        self.clientSecret = clientSecret
        self.password = password
    }
}

public struct DatabaseEncryption: Codable, Sendable, Equatable {
    /// What the person wants; the server applies it when it next starts.
    public var on: Bool
    /// How the file is stored now.
    public var encrypted: Bool

    public init(on: Bool, encrypted: Bool) {
        self.on = on
        self.encrypted = encrypted
    }
}

public struct SetDatabaseEncryption: Codable, Sendable, Equatable {
    public var on: Bool

    public init(on: Bool) {
        self.on = on
    }
}

/// `PUT /api/import/leafbot/file`: a backup of the earlier Leaf Bot app, kept for the import that names it.
public struct LeafbotUpload: Codable, Sendable, Equatable {
    public var upload: String

    public init(upload: String) {
        self.upload = upload
    }
}

/// `POST /api/import/leafbot`: imports the backup sent before, opened with its password.
public struct StartLeafbotImport: Codable, Sendable, Equatable {
    public var upload: String
    public var password: String

    public init(upload: String, password: String) {
        self.upload = upload
        self.password = password
    }
}

/// `GET /api/import/leafbot`: the last import, with what it did once it is done, in the language asked for.
public struct LeafbotImport: Codable, Sendable, Equatable {
    public var state: LeafbotImportState
    public var lines: [String]?
    public var error: String?

    public init(state: LeafbotImportState, lines: [String]? = nil, error: String? = nil) {
        self.state = state
        self.lines = lines
        self.error = error
    }
}

/// Where the server's import of a Leaf Bot backup is.
public enum LeafbotImportState: Codable, Sendable, Equatable {
    case running
    case done
    case failed
    case idle
    /// A value this app does not know yet.
    case unknown(String)

    public init(from decoder: any Decoder) throws {
        let s = try decoder.singleValueContainer().decode(String.self)
        switch s {
        case "running": self = .running
        case "done": self = .done
        case "failed": self = .failed
        case "idle": self = .idle
        default: self = .unknown(s)
        }
    }

    public func encode(to encoder: any Encoder) throws {
        var c = encoder.singleValueContainer()
        switch self {
        case .running: try c.encode("running")
        case .done: try c.encode("done")
        case .failed: try c.encode("failed")
        case .idle: try c.encode("idle")
        case .unknown(let s): try c.encode(s)
        }
    }
}

/// `PUT /api/import/transfer/file`: the export as the server read it, kept for the import that names it. Nothing has
/// been brought over yet.
public struct TransferPreview: Codable, Sendable, Equatable {
    public var upload: String
    /// What would come over and what would not, in the language asked for.
    public var lines: [String]
    /// The files of the bots' folders, which come over only when asked for, and their size in bytes.
    public var files: UInt64
    public var bytes: UInt64

    public init(upload: String, lines: [String], files: UInt64, bytes: UInt64) {
        self.upload = upload
        self.lines = lines
        self.files = files
        self.bytes = bytes
    }
}

/// `POST /api/import/transfer`: imports the export sent before.
public struct StartTransferImport: Codable, Sendable, Equatable {
    public var upload: String
    /// The bots' folders and the one they share come over too.
    public var files: Bool?

    public init(upload: String, files: Bool? = nil) {
        self.upload = upload
        self.files = files
    }
}

/// `GET /api/catalog`: the ready-made bots and the skills any bot can take, in the language the app asks in.
public struct Catalog: Codable, Sendable, Equatable {
    /// The ready-made bots shown first.
    public var featured: [String]?
    public var starterGroups: [CatalogGroup]?
    public var starters: [Starter]?
    public var skillGroups: [CatalogGroup]?
    public var skills: [CatalogSkill]?

    public init(featured: [String]? = nil, starterGroups: [CatalogGroup]? = nil, starters: [Starter]? = nil, skillGroups: [CatalogGroup]? = nil, skills: [CatalogSkill]? = nil) {
        self.featured = featured
        self.starterGroups = starterGroups
        self.starters = starters
        self.skillGroups = skillGroups
        self.skills = skills
    }
}

/// A heading of the catalog and what is under it, by id (a starter's) or name (a skill's).
public struct CatalogGroup: Codable, Sendable, Equatable {
    public var key: String
    public var name: String
    public var items: [String]

    public init(key: String, name: String, items: [String]) {
        self.key = key
        self.name = name
        self.items = items
    }
}

/// A ready-made bot: its words, the catalog skills it takes and the routines it brings, which are made switched
/// off so nothing runs before the person has looked.
public struct Starter: Codable, Sendable, Equatable {
    public var id: String
    public var name: String
    public var description: String
    public var instructions: String
    public var skills: [String]?
    public var routines: [StarterRoutine]?
    /// The connection catalog's services it works best with, most useful first; never connected for the person,
    /// since each asks for their own account.
    public var apps: [String]?
    /// The face (`object:<shape>`) and colour (`#rrggbb`) the bot made from it starts with.
    public var avatar: String?
    public var color: String?
    /// The bot made from it has a browser of its own, for a job done on websites.
    public var browser: Bool?

    public init(id: String, name: String, description: String, instructions: String, skills: [String]? = nil, routines: [StarterRoutine]? = nil, apps: [String]? = nil, avatar: String? = nil, color: String? = nil, browser: Bool? = nil) {
        self.id = id
        self.name = name
        self.description = description
        self.instructions = instructions
        self.skills = skills
        self.routines = routines
        self.apps = apps
        self.avatar = avatar
        self.color = color
        self.browser = browser
    }
}

public struct StarterRoutine: Codable, Sendable, Equatable {
    public var name: String
    public var prompt: String
    public var schedule: Schedule

    public init(name: String, prompt: String, schedule: Schedule) {
        self.name = name
        self.prompt = prompt
        self.schedule = schedule
    }
}

/// A skill of the catalog; `name` is the folder it is written to and the name the bot knows it by.
public struct CatalogSkill: Codable, Sendable, Equatable {
    public var name: String
    public var title: String
    public var description: String
    public var body: String

    public init(name: String, title: String, description: String, body: String) {
        self.name = name
        self.title = title
        self.description = description
        self.body = body
    }
}

public struct Tasks: Codable, Sendable, Equatable {
    public var tasks: [BoardTask]

    public init(tasks: [BoardTask]) {
        self.tasks = tasks
    }
}

/// `POST /api/tasks`. Given to a bot, the bot starts on it at once, or once the tasks it waits for are done.
public struct NewTask: Codable, Sendable, Equatable {
    public var title: String
    public var description: String?
    public var priority: TaskPriority?
    public var bot: String?
    public var labels: [String]?
    /// The id of the task it is part of, on the same board.
    public var parent: String?
    /// The ids of the tasks it waits for: given to a bot, it starts once they are done.
    public var needs: [String]?

    public init(title: String, description: String? = nil, priority: TaskPriority? = nil, bot: String? = nil, labels: [String]? = nil, parent: String? = nil, needs: [String]? = nil) {
        self.title = title
        self.description = description
        self.priority = priority
        self.bot = bot
        self.labels = labels
        self.parent = parent
        self.needs = needs
    }
}

/// `PATCH /api/tasks/{task}`: the fields given change. `bot` empty takes the task from its bot. A bot newly
/// given an open task starts on it, once the tasks it waits for are done; moved into progress, it starts at once.
public struct EditTask: Codable, Sendable, Equatable {
    public var title: String?
    public var description: String?
    public var status: TaskStatus?
    public var priority: TaskPriority?
    public var bot: String?
    public var labels: [String]?
    /// Empty takes it out of the task it is part of.
    public var parent: String?
    /// All it waits for, in place of what it waited for.
    public var needs: [String]?
    /// Its place in its column; a task moved to another column without one goes to the column's top.
    public var position: Double?

    public init(title: String? = nil, description: String? = nil, status: TaskStatus? = nil, priority: TaskPriority? = nil, bot: String? = nil, labels: [String]? = nil, parent: String? = nil, needs: [String]? = nil, position: Double? = nil) {
        self.title = title
        self.description = description
        self.status = status
        self.priority = priority
        self.bot = bot
        self.labels = labels
        self.parent = parent
        self.needs = needs
        self.position = position
    }
}

/// `POST /api/tasks/{task}/comments`. The person's comment on a task given to a bot sends the bot back to it.
public struct NewTaskComment: Codable, Sendable, Equatable {
    public var text: String

    public init(text: String) {
        self.text = text
    }
}

/// `POST /api/catalog/starters/{starter}`: makes the person a bot from a ready-made one.
public struct AddStarter: Codable, Sendable, Equatable {
    public var group: String?
    /// The IANA time zone its routines run in; the server's own when none.
    public var timezone: String?

    public init(group: String? = nil, timezone: String? = nil) {
        self.group = group
        self.timezone = timezone
    }
}

/// `POST /v1/signin/start`: a code goes to the address. The answer is the same whether or not it has an account.
public struct StartSignIn: Codable, Sendable, Equatable {
    public var email: String

    public init(email: String) {
        self.email = email
    }
}

/// `POST /v1/signin/finish`: the code from the email; the first sign-in makes the account.
public struct FinishSignIn: Codable, Sendable, Equatable {
    public var email: String
    public var code: String
    /// What the person calls this device (`Ada's iPhone`); shown in their list of sessions.
    public var device: String

    public init(email: String, code: String, device: String) {
        self.email = email
        self.code = code
        self.device = device
    }
}

/// The answer to a finished sign-in. `token` is sent as `Authorization: Bearer` from then on.
public struct SignedIn: Codable, Sendable, Equatable {
    public var token: String
    public var session: String
    public var account: Account

    public init(token: String, session: String, account: Account) {
        self.token = token
        self.session = session
        self.account = account
    }
}

public struct Account: Codable, Sendable, Equatable {
    public var id: String
    public var email: String
    public var name: String?

    public init(id: String, email: String, name: String? = nil) {
        self.id = id
        self.email = email
        self.name = name
    }
}

/// `PATCH /v1/me`.
public struct EditAccount: Codable, Sendable, Equatable {
    public var name: String

    public init(name: String) {
        self.name = name
    }
}

public struct DeviceSessions: Codable, Sendable, Equatable {
    public var sessions: [DeviceSession]

    public init(sessions: [DeviceSession]) {
        self.sessions = sessions
    }
}

/// A device signed in to the account (`GET /v1/sessions`).
public struct DeviceSession: Codable, Sendable, Equatable {
    public var id: String
    public var device: String
    public var createdAt: Int64
    public var lastSeenAt: Int64
    /// The session the request came from.
    public var current: Bool

    public init(id: String, device: String, createdAt: Int64, lastSeenAt: Int64, current: Bool) {
        self.id = id
        self.device = device
        self.createdAt = createdAt
        self.lastSeenAt = lastSeenAt
        self.current = current
    }
}

/// `POST /v1/servers`.
public struct NewServer: Codable, Sendable, Equatable {
    public var name: String

    public init(name: String) {
        self.name = name
    }
}

public struct AccountServers: Codable, Sendable, Equatable {
    public var servers: [AccountServer]

    public init(servers: [AccountServer]) {
        self.servers = servers
    }
}

/// A server as one person sees it in their account.
public struct AccountServer: Codable, Sendable, Equatable {
    public var id: String
    public var name: String
    /// The address the server reported; none until it is linked and reports one.
    public var url: String?
    public var role: Role
    /// Whether the server has been linked to the account service.
    public var linked: Bool

    public init(id: String, name: String, url: String? = nil, role: Role, linked: Bool) {
        self.id = id
        self.name = name
        self.url = url
        self.role = role
        self.linked = linked
    }
}

/// A one-time token the server uses to link itself (`openrustbot-server link <token>`).
public struct LinkToken: Codable, Sendable, Equatable {
    public var server: String
    public var token: String
    public var expiresAt: Int64

    public init(server: String, token: String, expiresAt: Int64) {
        self.server = server
        self.token = token
        self.expiresAt = expiresAt
    }
}

public struct Members: Codable, Sendable, Equatable {
    public var members: [Member]

    public init(members: [Member]) {
        self.members = members
    }
}

/// Someone who may use a server.
public struct Member: Codable, Sendable, Equatable {
    /// The membership.
    public var id: String
    public var account: String
    public var email: String
    public var name: String?
    public var role: Role
    /// The server's own id for this person, when known.
    public var person: String?

    public init(id: String, account: String, email: String, name: String? = nil, role: Role, person: String? = nil) {
        self.id = id
        self.account = account
        self.email = email
        self.name = name
        self.role = role
        self.person = person
    }
}

/// `PATCH /v1/servers/{server}/members/{member}`.
public struct EditMember: Codable, Sendable, Equatable {
    public var role: Role

    public init(role: Role) {
        self.role = role
    }
}

/// `POST /v1/servers/{server}/invites`.
public struct NewInvite: Codable, Sendable, Equatable {
    public var email: String
    public var role: Role
    /// The server's id for the person, when the invite is for someone it knows already.
    public var person: String?

    public init(email: String, role: Role, person: String? = nil) {
        self.email = email
        self.role = role
        self.person = person
    }
}

public struct Invites: Codable, Sendable, Equatable {
    public var invites: [Invite]

    public init(invites: [Invite]) {
        self.invites = invites
    }
}

/// An invite to a server, for one address. The person accepts it signed in with that address.
public struct Invite: Codable, Sendable, Equatable {
    public var id: String
    public var server: String
    public var serverName: String
    public var email: String
    public var role: Role
    public var expiresAt: Int64

    public init(id: String, server: String, serverName: String, email: String, role: Role, expiresAt: Int64) {
        self.id = id
        self.server = server
        self.serverName = serverName
        self.email = email
        self.role = role
        self.expiresAt = expiresAt
    }
}

public struct HostInvites: Codable, Sendable, Equatable {
    public var invites: [HostInvite]

    public init(invites: [HostInvite]) {
        self.invites = invites
    }
}

/// An invite the openrustbot.com account keeps for the server (`GET /api/account/invites`), as its host routes give it.
public struct HostInvite: Codable, Sendable, Equatable {
    public var id: String
    public var role: Role
    /// None for a link that anyone may accept.
    public var email: String?
    public var createdAt: Int64
    public var expiresAt: Int64
    /// The mail with the invite did not arrive.
    public var undelivered: Bool?
    /// The person on the server it is for.
    public var person: String?

    public init(id: String, role: Role, email: String? = nil, createdAt: Int64, expiresAt: Int64, undelivered: Bool? = nil, person: String? = nil) {
        self.id = id
        self.role = role
        self.email = email
        self.createdAt = createdAt
        self.expiresAt = expiresAt
        self.undelivered = undelivered
        self.person = person
    }
}

/// The answer to `POST /api/account/invites`.
public struct HostInviteMade: Codable, Sendable, Equatable {
    public var id: String
    public var expiresAt: Int64

    public init(id: String, expiresAt: Int64) {
        self.id = id
        self.expiresAt = expiresAt
    }
}

/// `POST /v1/servers/{server}/tickets`: a ticket to show the server.
public struct Ticket: Codable, Sendable, Equatable {
    public var token: String
    public var expiresAt: Int64

    public init(token: String, expiresAt: Int64) {
        self.token = token
        self.expiresAt = expiresAt
    }
}

/// What a pairing QR code holds: where the server is and a one-time code it redeems for a device session, so a
/// phone pairs even when it cannot reach the account service.
public struct PairCode: Codable, Sendable, Equatable {
    /// The server's address.
    public var url: String
    /// The server's id at the account service, when it is linked.
    public var server: String?
    public var code: String

    public init(url: String, server: String? = nil, code: String) {
        self.url = url
        self.server = server
        self.code = code
    }
}

/// `POST /api/sessions/pair`: a device trades the code from the QR code for a session of its own.
public struct PairDevice: Codable, Sendable, Equatable {
    public var code: String
    public var device: String

    public init(code: String, device: String) {
        self.code = code
        self.device = device
    }
}

/// `POST /api/sessions/ticket`: a device trades a ticket from the account service for a session of its own.
public struct TicketDevice: Codable, Sendable, Equatable {
    public var ticket: String
    public var device: String

    public init(ticket: String, device: String) {
        self.ticket = ticket
        self.device = device
    }
}

public struct ServerSessions: Codable, Sendable, Equatable {
    public var sessions: [ServerSession]

    public init(sessions: [ServerSession]) {
        self.sessions = sessions
    }
}

/// A device with a session on this server (`GET /api/sessions`).
public struct ServerSession: Codable, Sendable, Equatable {
    public var id: String
    public var device: String
    public var createdAt: Int64
    public var lastSeenAt: Int64
    public var expiresAt: Int64?
    /// The session this request came with.
    public var current: Bool

    public init(id: String, device: String, createdAt: Int64, lastSeenAt: Int64, expiresAt: Int64? = nil, current: Bool) {
        self.id = id
        self.device = device
        self.createdAt = createdAt
        self.lastSeenAt = lastSeenAt
        self.expiresAt = expiresAt
        self.current = current
    }
}

/// `POST /api/link`: the owner links the server to an account service with the token it gave.
public struct LinkAccount: Codable, Sendable, Equatable {
    /// The account service, like `https://account.example.com`. Empty with an install code: openrustbot.com's.
    public var service: String?
    /// A link token from the server's own account service, or an install code from openrustbot.com.
    public var token: String

    public init(service: String? = nil, token: String) {
        self.service = service
        self.token = token
    }
}

/// `GET /api/link`: whether the server is linked, and how its member list stands.
public struct LinkStatus: Codable, Sendable, Equatable {
    public var linked: Bool
    public var service: String?
    public var server: String?
    /// The address phones are given; the server tells the account service.
    public var url: String?
    /// Unix ms of the last member list read from the account service.
    public var checkedAt: Int64?
    /// Why the last read failed, when it did.
    public var error: String?

    public init(linked: Bool, service: String? = nil, server: String? = nil, url: String? = nil, checkedAt: Int64? = nil, error: String? = nil) {
        self.linked = linked
        self.service = service
        self.server = server
        self.url = url
        self.checkedAt = checkedAt
        self.error = error
    }
}

/// `PUT /api/bots/{bot}/shares`: everyone the bot is shared with, replacing the list.
public struct BotShares: Codable, Sendable, Equatable {
    public var shares: [BotShare]
    /// Sharing the bot for the first time also opens the person's main chat with it to those it is shared with. Said
    /// by a client that tells the person so; an older one does not, and the chat stays closed until they are asked.
    public var together: Bool?

    public init(shares: [BotShare], together: Bool? = nil) {
        self.shares = shares
        self.together = together
    }
}

/// `POST /api/bots/{bot}/guests`: shares the bot, to talk with, with whoever has the address. Someone who is not on the
/// server is sent an invite and comes in as a guest.
public struct InviteGuest: Codable, Sendable, Equatable {
    public var email: String

    public init(email: String) {
        self.email = email
    }
}

/// `PUT /api/chats/{chat}/together`: opens the person's chat with a bot of theirs to those the bot is shared with, or
/// keeps it to the person.
public struct SetTogether: Codable, Sendable, Equatable {
    public var together: Bool

    public init(together: Bool) {
        self.together = together
    }
}

/// `POST /api/chats/{chat}/typing`: the person writes in a chat others read too (sent at most every three seconds while
/// they do), or stopped without sending. What they write is not sent.
public struct SetTyping: Codable, Sendable, Equatable {
    public var on: Bool

    public init(on: Bool) {
        self.on = on
    }
}

/// `PUT /api/chats/{chat}/read`: the person has read the chat up to `at`, the `created_at` of the last message they saw.
public struct ReadChat: Codable, Sendable, Equatable {
    public var at: Int64

    public init(at: Int64) {
        self.at = at
    }
}

/// One linked account.
public struct WhatsAppStatus: Codable, Sendable, Equatable {
    /// The link's id; empty when the person has none.
    public var id: String?
    public var state: WhatsAppState
    /// What the QR code holds while `linking`; it changes every minute or so, so a client reads the status again.
    public var qr: String?
    /// The code to type on the phone (Linked devices, Link with phone number instead), when a number was given.
    public var pairCode: String?
    /// Until when the link in progress waits, in Unix milliseconds.
    public var linkUntil: Int64?
    /// The linked account's number, digits only with the country code.
    public var number: String?
    /// The name the linked account goes by on WhatsApp.
    public var name: String?
    /// Why the link stopped or did not finish: `expired`, `loggedOut`, `unreachable`, `banned`, `outdated`,
    /// `replaced`, `otherAccount` (the phone linked another account than the link's) or `failed`; none while it works.
    public var error: String?
    public var reads: WhatsAppReads?
    /// Drafts of this link waiting for the person to send them.
    public var drafts: UInt32?

    public init(id: String? = nil, state: WhatsAppState, qr: String? = nil, pairCode: String? = nil, linkUntil: Int64? = nil, number: String? = nil, name: String? = nil, error: String? = nil, reads: WhatsAppReads? = nil, drafts: UInt32? = nil) {
        self.id = id
        self.state = state
        self.qr = qr
        self.pairCode = pairCode
        self.linkUntil = linkUntil
        self.number = number
        self.name = name
        self.error = error
        self.reads = reads
        self.drafts = drafts
    }
}

/// Where a link stands. Each of these enums reads a value a newer server sends as `Unknown`, so an older app still
/// shows the rest of the answer.
public enum WhatsAppState: Codable, Sendable, Equatable {
    case connected
    case off
    case linking
    case connecting
    case error
    /// A value this app does not know yet.
    case unknown(String)

    public init(from decoder: any Decoder) throws {
        let s = try decoder.singleValueContainer().decode(String.self)
        switch s {
        case "connected": self = .connected
        case "off": self = .off
        case "linking": self = .linking
        case "connecting": self = .connecting
        case "error": self = .error
        default: self = .unknown(s)
        }
    }

    public func encode(to encoder: any Encoder) throws {
        var c = encoder.singleValueContainer()
        switch self {
        case .connected: try c.encode("connected")
        case .off: try c.encode("off")
        case .linking: try c.encode("linking")
        case .connecting: try c.encode("connecting")
        case .error: try c.encode("error")
        case .unknown(let s): try c.encode(s)
        }
    }
}

/// Which chats a link reads and keeps, groups among them.
public enum WhatsAppReads: Codable, Sendable, Equatable {
    case none
    case all
    case chosen
    /// A value this app does not know yet.
    case unknown(String)

    public init(from decoder: any Decoder) throws {
        let s = try decoder.singleValueContainer().decode(String.self)
        switch s {
        case "none": self = .none
        case "all": self = .all
        case "chosen": self = .chosen
        default: self = .unknown(s)
        }
    }

    public func encode(to encoder: any Encoder) throws {
        var c = encoder.singleValueContainer()
        switch self {
        case .none: try c.encode("none")
        case .all: try c.encode("all")
        case .chosen: try c.encode("chosen")
        case .unknown(let s): try c.encode(s)
        }
    }
}

/// `POST /api/whatsapp/links` (a new account) and `POST /api/whatsapp/links/{id}/link` (the same account again, in
/// place of the device linked now once the new one is used).
public struct LinkWhatsApp: Codable, Sendable, Equatable {
    /// The number of the account to link, with the country code: then a pairing code is shown too, for a phone that
    /// cannot scan the screen the QR code is on.
    public var phone: String?

    public init(phone: String? = nil) {
        self.phone = phone
    }
}

/// `GET /api/whatsapp`: the person's linked accounts, oldest first.
public struct WhatsAppLinks: Codable, Sendable, Equatable {
    public var links: [WhatsAppStatus]

    public init(links: [WhatsAppStatus]) {
        self.links = links
    }
}

/// `PATCH /api/whatsapp/links/{id}`: what the link reads.
public struct UpdateWhatsApp: Codable, Sendable, Equatable {
    public var reads: WhatsAppReads?

    public init(reads: WhatsAppReads? = nil) {
        self.reads = reads
    }
}

/// `GET /api/whatsapp/links/{id}/chats`: the link's chats (groups among them), newest first, `q` narrowing them by
/// name or number.
public struct WhatsAppChats: Codable, Sendable, Equatable {
    public var chats: [WhatsAppChat]

    public init(chats: [WhatsAppChat]) {
        self.chats = chats
    }
}

/// A chat of a link.
public struct WhatsAppChat: Codable, Sendable, Equatable {
    /// The other side's number (digits with the country code), or the chat's WhatsApp address: a group's ends `@g.us`.
    public var chat: String
    public var group: Bool?
    public var name: String?
    /// What the person set; none follows the link's `reads`.
    public var rule: WhatsAppRule?
    /// Whether the link reads it now.
    public var read: Bool
    /// When its newest kept message came, in Unix milliseconds.
    public var lastAt: Int64?

    public init(chat: String, group: Bool? = nil, name: String? = nil, rule: WhatsAppRule? = nil, read: Bool, lastAt: Int64? = nil) {
        self.chat = chat
        self.group = group
        self.name = name
        self.rule = rule
        self.read = read
        self.lastAt = lastAt
    }
}

/// What the person set for one chat.
public enum WhatsAppRule: Codable, Sendable, Equatable {
    case read
    case skip
    /// A value this app does not know yet.
    case unknown(String)

    public init(from decoder: any Decoder) throws {
        let s = try decoder.singleValueContainer().decode(String.self)
        switch s {
        case "read": self = .read
        case "skip": self = .skip
        default: self = .unknown(s)
        }
    }

    public func encode(to encoder: any Encoder) throws {
        var c = encoder.singleValueContainer()
        switch self {
        case .read: try c.encode("read")
        case .skip: try c.encode("skip")
        case .unknown(let s): try c.encode(s)
        }
    }
}

/// `PUT /api/whatsapp/links/{id}/chats`: sets what one chat does, naming it by its number or address (a number need
/// not have written yet, so a chat can be set aside before its first message).
public struct SetWhatsAppChat: Codable, Sendable, Equatable {
    public var chat: String
    /// None goes back to following the link's `reads`.
    public var rule: WhatsAppRule?

    public init(chat: String, rule: WhatsAppRule? = nil) {
        self.chat = chat
        self.rule = rule
    }
}

/// `GET /api/whatsapp/drafts`: the drafts waiting for the person, newest first.
public struct WhatsAppDrafts: Codable, Sendable, Equatable {
    public var drafts: [WhatsAppDraft]

    public init(drafts: [WhatsAppDraft]) {
        self.drafts = drafts
    }
}

/// A message a bot wrote to send from a link.
public struct WhatsAppDraft: Codable, Sendable, Equatable {
    public var id: String
    public var link: String
    public var chat: String
    /// The chat's name, when known.
    public var chatName: String?
    public var text: String
    /// The bot that wrote it.
    public var bot: String?
    public var state: WhatsAppDraftState
    public var error: String?
    public var createdAt: Int64

    public init(id: String, link: String, chat: String, chatName: String? = nil, text: String, bot: String? = nil, state: WhatsAppDraftState, error: String? = nil, createdAt: Int64) {
        self.id = id
        self.link = link
        self.chat = chat
        self.chatName = chatName
        self.text = text
        self.bot = bot
        self.state = state
        self.error = error
        self.createdAt = createdAt
    }
}

/// Where a draft stands.
public enum WhatsAppDraftState: Codable, Sendable, Equatable {
    case sending
    case sent
    case failed
    case draft
    case dropped
    /// A value this app does not know yet.
    case unknown(String)

    public init(from decoder: any Decoder) throws {
        let s = try decoder.singleValueContainer().decode(String.self)
        switch s {
        case "sending": self = .sending
        case "sent": self = .sent
        case "failed": self = .failed
        case "draft": self = .draft
        case "dropped": self = .dropped
        default: self = .unknown(s)
        }
    }

    public func encode(to encoder: any Encoder) throws {
        var c = encoder.singleValueContainer()
        switch self {
        case .sending: try c.encode("sending")
        case .sent: try c.encode("sent")
        case .failed: try c.encode("failed")
        case .draft: try c.encode("draft")
        case .dropped: try c.encode("dropped")
        case .unknown(let s): try c.encode(s)
        }
    }
}

public struct BrowserSaysWatching: Codable, Sendable, Equatable {

    public init() {
    }
}

public struct BrowserSaysFailed: Codable, Sendable, Equatable {
    public var error: String

    public init(error: String) {
        self.error = error
    }
}

public struct BrowserSaysClosed: Codable, Sendable, Equatable {

    public init() {
    }
}

/// What the server tells the app watching the bot's browser.
public enum BrowserSays: Codable, Sendable, Equatable {
    /// The person watches; the bot goes on browsing.
    case watching(BrowserSaysWatching)
    case view(BrowserView)
    /// What the person asked could not be done.
    case failed(BrowserSaysFailed)
    /// The browser closed: the bot left it unused, or it stopped.
    case closed(BrowserSaysClosed)
    /// A `kind` this app does not know yet.
    case unknown(String)

    private enum TagKey: String, CodingKey { case tag = "kind" }

    public init(from decoder: any Decoder) throws {
        let tag = try decoder.container(keyedBy: TagKey.self).decode(String.self, forKey: .tag)
        switch tag {
        case "watching": self = .watching(try BrowserSaysWatching(from: decoder))
        case "view": self = .view(try BrowserView(from: decoder))
        case "failed": self = .failed(try BrowserSaysFailed(from: decoder))
        case "closed": self = .closed(try BrowserSaysClosed(from: decoder))
        default: self = .unknown(tag)
        }
    }

    public func encode(to encoder: any Encoder) throws {
        var c = encoder.container(keyedBy: TagKey.self)
        switch self {
        case .watching(let v): try c.encode("watching", forKey: .tag); try v.encode(to: encoder)
        case .view(let v): try c.encode("view", forKey: .tag); try v.encode(to: encoder)
        case .failed(let v): try c.encode("failed", forKey: .tag); try v.encode(to: encoder)
        case .closed(let v): try c.encode("closed", forKey: .tag); try v.encode(to: encoder)
        case .unknown(let t): try c.encode(t, forKey: .tag)
        }
    }
}

public struct BrowserTab: Codable, Sendable, Equatable {
    public var id: String
    public var title: String
    public var url: String

    public init(id: String, title: String, url: String) {
        self.id = id
        self.title = title
        self.url = url
    }
}

/// A part of a page a person pointed at.
public struct PagePart: Codable, Sendable, Equatable {
    /// What it is: `button`, `link`, `input (text)`, else its tag.
    public var what: String
    /// Its name or words, cut short; empty when it has none, such as a picture without a description.
    public var label: String
    /// Left, top, width and height in the part of the page in view, in the page's CSS pixels.
    public var place: [Double]

    public init(what: String, label: String, place: [Double]) {
        self.what = what
        self.label = label
        self.place = place
    }
}

/// The bot's browser as the watching app shows it.
public struct BrowserView: Codable, Sendable, Equatable {
    /// The person holds the browser: its mouse and keyboard are theirs, and the bot's browser steps wait.
    public var held: Bool
    /// The person asked for the browser, and the bot's step in it ends first.
    public var waiting: Bool
    /// The bot's browser tool running now, by its name.
    public var doing: String?
    public var tabs: [BrowserTab]
    /// The id of the tab on the screen: the one the bot drives.
    public var shown: String
    public var back: Bool
    public var forward: Bool
    /// Where the bot's mouse is on the page, in the page's CSS pixels, once it has moved there.
    public var pointer: [Double]?
    /// How many times the bot has clicked: a new count is a click where the pointer is.
    public var clicks: UInt64?
    /// This server takes [`BrowserAsk::Point`].
    public var points: Bool?
    /// This server takes [`BrowserAsk::Forget`].
    public var forgets: Bool?
    /// The part of the page the person pointed at, which the next message they write there is about.
    public var pointed: PagePart?

    public init(held: Bool, waiting: Bool, doing: String? = nil, tabs: [BrowserTab], shown: String, back: Bool, forward: Bool, pointer: [Double]? = nil, clicks: UInt64? = nil, points: Bool? = nil, forgets: Bool? = nil, pointed: PagePart? = nil) {
        self.held = held
        self.waiting = waiting
        self.doing = doing
        self.tabs = tabs
        self.shown = shown
        self.back = back
        self.forward = forward
        self.pointer = pointer
        self.clicks = clicks
        self.points = points
        self.forgets = forgets
        self.pointed = pointed
    }
}

public struct BrowserAskTake: Codable, Sendable, Equatable {

    public init() {
    }
}

public struct BrowserAskRelease: Codable, Sendable, Equatable {

    public init() {
    }
}

public struct BrowserAskBack: Codable, Sendable, Equatable {

    public init() {
    }
}

public struct BrowserAskForward: Codable, Sendable, Equatable {

    public init() {
    }
}

public struct BrowserAskReload: Codable, Sendable, Equatable {

    public init() {
    }
}

public struct BrowserAskStop: Codable, Sendable, Equatable {

    public init() {
    }
}

public struct BrowserAskOpen: Codable, Sendable, Equatable {
    public var address: String

    public init(address: String) {
        self.address = address
    }
}

public struct BrowserAskNewTab: Codable, Sendable, Equatable {

    public init() {
    }
}

public struct BrowserAskSelect: Codable, Sendable, Equatable {
    public var tab: String

    public init(tab: String) {
        self.tab = tab
    }
}

public struct BrowserAskClose: Codable, Sendable, Equatable {
    public var tab: String

    public init(tab: String) {
        self.tab = tab
    }
}

public struct BrowserAskForget: Codable, Sendable, Equatable {
    public var address: String

    public init(address: String) {
        self.address = address
    }
}

public struct BrowserAskTouch: Codable, Sendable, Equatable {

    public init() {
    }
}

public struct BrowserAskPoint: Codable, Sendable, Equatable {
    public var x: Double
    public var y: Double

    public init(x: Double, y: Double) {
        self.x = x
        self.y = y
    }
}

public struct BrowserAskUnpoint: Codable, Sendable, Equatable {

    public init() {
    }
}

/// What the watching app asks of the bot's browser. All but [`BrowserAsk::Take`] and pointing are done only while the
/// person holds it.
public enum BrowserAsk: Codable, Sendable, Equatable {
    case take(BrowserAskTake)
    case release(BrowserAskRelease)
    case back(BrowserAskBack)
    case forward(BrowserAskForward)
    case reload(BrowserAskReload)
    case stop(BrowserAskStop)
    /// An address, or words to search for.
    case open(BrowserAskOpen)
    case newTab(BrowserAskNewTab)
    case select(BrowserAskSelect)
    case close(BrowserAskClose)
    /// Forgets what the site of this address keeps in the browser: its cookies, the sign-in among them, and what its
    /// pages store. The address is the one the person was asked about, as the page may have gone on since.
    case forget(BrowserAskForget)
    /// The person used the page the app's browser engine draws, which is theirs and the bot's at once: the bot's next
    /// step in the browser waits for them to pause.
    case touch(BrowserAskTouch)
    /// The part of the page at this place, in the page's CSS pixels, is what the person's next message is about. Done
    /// whoever holds the browser, as it changes nothing in the page.
    case point(BrowserAskPoint)
    /// The next message is about no part of the page after all.
    case unpoint(BrowserAskUnpoint)
    /// A `kind` this app does not know yet.
    case unknown(String)

    private enum TagKey: String, CodingKey { case tag = "kind" }

    public init(from decoder: any Decoder) throws {
        let tag = try decoder.container(keyedBy: TagKey.self).decode(String.self, forKey: .tag)
        switch tag {
        case "take": self = .take(try BrowserAskTake(from: decoder))
        case "release": self = .release(try BrowserAskRelease(from: decoder))
        case "back": self = .back(try BrowserAskBack(from: decoder))
        case "forward": self = .forward(try BrowserAskForward(from: decoder))
        case "reload": self = .reload(try BrowserAskReload(from: decoder))
        case "stop": self = .stop(try BrowserAskStop(from: decoder))
        case "open": self = .open(try BrowserAskOpen(from: decoder))
        case "new_tab": self = .newTab(try BrowserAskNewTab(from: decoder))
        case "select": self = .select(try BrowserAskSelect(from: decoder))
        case "close": self = .close(try BrowserAskClose(from: decoder))
        case "forget": self = .forget(try BrowserAskForget(from: decoder))
        case "touch": self = .touch(try BrowserAskTouch(from: decoder))
        case "point": self = .point(try BrowserAskPoint(from: decoder))
        case "unpoint": self = .unpoint(try BrowserAskUnpoint(from: decoder))
        default: self = .unknown(tag)
        }
    }

    public func encode(to encoder: any Encoder) throws {
        var c = encoder.container(keyedBy: TagKey.self)
        switch self {
        case .take(let v): try c.encode("take", forKey: .tag); try v.encode(to: encoder)
        case .release(let v): try c.encode("release", forKey: .tag); try v.encode(to: encoder)
        case .back(let v): try c.encode("back", forKey: .tag); try v.encode(to: encoder)
        case .forward(let v): try c.encode("forward", forKey: .tag); try v.encode(to: encoder)
        case .reload(let v): try c.encode("reload", forKey: .tag); try v.encode(to: encoder)
        case .stop(let v): try c.encode("stop", forKey: .tag); try v.encode(to: encoder)
        case .open(let v): try c.encode("open", forKey: .tag); try v.encode(to: encoder)
        case .newTab(let v): try c.encode("new_tab", forKey: .tag); try v.encode(to: encoder)
        case .select(let v): try c.encode("select", forKey: .tag); try v.encode(to: encoder)
        case .close(let v): try c.encode("close", forKey: .tag); try v.encode(to: encoder)
        case .forget(let v): try c.encode("forget", forKey: .tag); try v.encode(to: encoder)
        case .touch(let v): try c.encode("touch", forKey: .tag); try v.encode(to: encoder)
        case .point(let v): try c.encode("point", forKey: .tag); try v.encode(to: encoder)
        case .unpoint(let v): try c.encode("unpoint", forKey: .tag); try v.encode(to: encoder)
        case .unknown(let t): try c.encode(t, forKey: .tag)
        }
    }
}
