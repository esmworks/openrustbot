// Generated from crates/protocol by `cargo run -p protocol --bin gen`. Do not edit.

package com.openrustbot.kit

import kotlinx.serialization.Serializable

// From the server to a client, over the WebSocket.
@Serializable(with = ServerMsgSerializer::class)
sealed interface ServerMsg

// The first message after `subscribe`: the `rev` of the last change it sends this client now (or `since`, when
// none), so a client knows when it has caught up. The changes after `since` follow, then the live stream. A
// client drops its live turn when it gets `hello`, since a snapshot follows.
@Serializable
data class ServerMsgHello(
    val rev: Long,
    val minApp: String,
    val serverVersion: String,
) : ServerMsg

// A saved message, new or changed. `about` says what the answer that ends a turn is news of, a routine's run or
// the person's own words: the chat alone does not tell, as they may write in it while a run goes on. `hushed` says
// a bot's message is no news for the person, so no notice is made of it: it is for another bot, a trial's, or not
// yet the end of the work.
@Serializable
data class ServerMsgMessage(
    val rev: Long,
    val message: ChatMessage,
    val about: NoticeKind? = null,
    val hushed: Boolean? = null,
) : ServerMsg

// A turn started; carries no `rev`.
@Serializable
data class ServerMsgTurnStarted(
    val chat: String,
    val turn: String,
    val bot: String,
) : ServerMsg

// Text added to the turn; carries no `rev`.
@Serializable
data class ServerMsgDelta(
    val chat: String,
    val turn: String,
    val text: String,
) : ServerMsg

// Words added to what the bot thinks before it answers or acts; carries no `rev`. When the turn's last part
// is an open `thought` they are added to it, otherwise a new one starts at `at`. The next `delta` or `tool`
// closes it.
@Serializable
data class ServerMsgThought(
    val chat: String,
    val turn: String,
    val text: String,
    val at: Long,
) : ServerMsg

// A tool call of the turn started or ended, or the bot said what it does with it; carries no `rev`.
@Serializable
data class ServerMsgTool(
    val chat: String,
    val turn: String,
    val id: String,
    val name: String,
    val status: ToolStatus,
    // What the bot said it does with the call ("Checking the disk space"), once it has said so.
    val title: String? = null,
    // Why the call failed, in its tool's words and shortened, when it failed and the tool said why.
    val error: String? = null,
) : ServerMsg

// A message was saved while the turn ran, and stands after what the turn wrote until then: its place is put in the
// turn's parts by [`turn_parts::place`]. Follows the message; carries no `rev`.
@Serializable
data class ServerMsgTurnPlaced(
    val chat: String,
    val turn: String,
    val message: String,
) : ServerMsg

// To a client that connects while a turn runs: the parts written so far, in order.
@Serializable
data class ServerMsgTurnSnapshot(
    val chat: String,
    val turn: String,
    val bot: String,
    val parts: List<Part>,
) : ServerMsg

// A bot, new or changed (an archived bot has `archived: true`).
@Serializable
data class ServerMsgBot(
    val rev: Long,
    val bot: Bot,
) : ServerMsg

// A group of the sidebar, new or changed.
@Serializable
data class ServerMsgGroup(
    val rev: Long,
    val group: Group,
) : ServerMsg

// A group was removed; its bots are ungrouped (a `bot` event follows for each).
@Serializable
data class ServerMsgGroupDeleted(
    val rev: Long,
    val id: String,
) : ServerMsg

// A chat, new or changed.
@Serializable
data class ServerMsgChat(
    val rev: Long,
    val chat: Chat,
) : ServerMsg

// A routine, new or changed (also after each run: its last and next run).
@Serializable
data class ServerMsgRoutine(
    val rev: Long,
    val routine: Routine,
) : ServerMsg

@Serializable
data class ServerMsgRoutineDeleted(
    val rev: Long,
    val id: String,
) : ServerMsg

// A bot is no longer shared with the person; their chats with it stay, to read.
@Serializable
data class ServerMsgBotUnshared(
    val rev: Long,
    val id: String,
) : ServerMsg

// A card, new or changed: shown, answered, closed. Its turn has a `card` part where it shows.
@Serializable
data class ServerMsgCard(
    val rev: Long,
    val card: Card,
) : ServerMsg

// Where `person` keeps these bots in their sidebar, changed; only that person is sent it.
@Serializable
data class ServerMsgPlaces(
    val rev: Long,
    val person: String,
    val places: List<BotPlace>,
) : ServerMsg

// `person` deleted these chats, with their messages, cards and files; only that person is sent it.
@Serializable
data class ServerMsgChatsDeleted(
    val rev: Long,
    val person: String,
    val chats: List<String>,
) : ServerMsg

// A task of `person`'s board, new or changed; only that person is sent it.
@Serializable
data class ServerMsgTask(
    val rev: Long,
    val person: String,
    val task: BoardTask,
) : ServerMsg

@Serializable
data class ServerMsgTaskDeleted(
    val rev: Long,
    val person: String,
    val id: String,
) : ServerMsg

// Messages of `chat` were deleted, or taken back with all that came after them.
@Serializable
data class ServerMsgMessagesDeleted(
    val rev: Long,
    val chat: String,
    val ids: List<String>,
) : ServerMsg

// The skills bots proposed to `person` changed (one came, or one was answered); only that person is sent it. A
// client reads `GET /api/skill-suggestions` again.
@Serializable
data class ServerMsgSkillSuggestionsChanged(
    val rev: Long,
    val person: String,
) : ServerMsg

// The changes suggested to the instructions of a bot changed (one came, or one was answered); only `person`, whose
// they are, is sent it. A client reads `GET /api/instruction-suggestions` again.
@Serializable
data class ServerMsgInstructionSuggestionsChanged(
    val rev: Long,
    val person: String,
) : ServerMsg

// The notes suggested to `person` from their bots' finished work changed; only they are sent it. A client reads
// `GET /api/note-suggestions` again.
@Serializable
data class ServerMsgNoteSuggestionsChanged(
    val rev: Long,
    val person: String,
) : ServerMsg

// The GitHub repositories on `person`'s board, or how reading them goes, changed; only they are sent it. A client
// that shows them reads `GET /api/bots/{bot}/github-repos` again.
@Serializable
data class ServerMsgGithubReposChanged(
    val rev: Long,
    val person: String,
) : ServerMsg

// The cases of `bot`, or how `person`'s last run of them goes, changed; only `person` is sent it. A client that
// shows them reads `GET /api/bots/{bot}/cases` again.
@Serializable
data class ServerMsgBehaviourCasesChanged(
    val rev: Long,
    val person: String,
    val bot: String,
) : ServerMsg

// A connection of `person` changed where no request of theirs could hear it, as when a sign-in finishes in the
// browser; only that person is sent it. A client that shows the connections reads `GET /api/connections` again.
@Serializable
data class ServerMsgConnectionsChanged(
    val rev: Long,
    val person: String,
) : ServerMsg

// The name, profile or picture of `person` changed, on another of their devices as likely as on this one; only
// that person is sent it. A client that shows them reads `GET /api/profile` again.
@Serializable
data class ServerMsgProfileChanged(
    val rev: Long,
    val person: String,
) : ServerMsg

// Who is on the server changed: someone joined, left, or has another role or name; carries no `rev`, so a client
// from before it does not wait for a change it cannot read. A client that shows the people reads `GET /api/people`
// again, also on `hello`, as one sent while it was away is not sent again.
@Serializable
data object ServerMsgPeopleChanged : ServerMsg

// What `person` hears of changed, on another of their devices as likely as on this one; carries no `rev`, as
// `people.changed`, and only that person is sent it. A client that goes by the choices reads `GET /api/push` again,
// also when it connects.
@Serializable
data class ServerMsgNoticeChoicesChanged(
    val person: String,
) : ServerMsg

// A bot's computer changed: it woke, slept, a person took or gave back its mouse and keyboard, or the bot began
// or ended a step on it; carries no `rev`. Only the bot's owner is sent it.
@Serializable
data class ServerMsgComputer(
    val state: ComputerState,
) : ServerMsg

// How much of a subscription's usage limits is used, newly heard; carries no `rev`. `account` is a Claude
// account's id from `GET /api/accounts` (`default` for the server's own sign-in), `antigravity` or `codex` for the
// bots' logins, sent to everyone as every bot on it runs against it; or `opencode-go:<person>` for a person's
// OpenCode Go key, sent to that person alone. A client that connects is sent the last one of each it may see.
@Serializable
data class ServerMsgPlan(
    val account: String,
    val plan: PlanUsage,
) : ServerMsg

// The work a chat's bot left running in the background, whole each time it changes and empty once none runs;
// carries no `rev`. A client that connects is sent every chat's, after `hello`, which clears what it kept.
@Serializable
data class ServerMsgBackground(
    val chat: String,
    val work: List<BackgroundWork>,
) : ServerMsg

// The goal a chat's bot goes on toward by itself, whole each time it changes and none once it ended; carries no
// `rev`. A client that connects is sent every chat's, after `hello`, which clears what it kept.
@Serializable
data class ServerMsgGoal(
    val chat: String,
    val goal: ChatGoal? = null,
) : ServerMsg

// The messages people wrote in a chat that its bot has yet to read, whole each time they change and empty once none
// waits; carries no `rev`. `other_work` says that the turn they wait behind does work of its own (a routine's run, a
// task, another bot's question), which reading one now would cut. A client that connects is sent every chat's,
// after `hello`, which clears what it kept. A group chat's are not told.
@Serializable
data class ServerMsgWaiting(
    val chat: String,
    val messages: List<WaitingMessage>,
    val otherWork: Boolean,
) : ServerMsg

// The file a running turn's call `id` is writing, now and then while the model writes it; carries no `rev` and is
// not sent again to a client that connects. `lines` is how many there are so far and `text` the last of them. It
// is over when that call ends, another begins or the turn ends.
@Serializable
data class ServerMsgWriting(
    val chat: String,
    val turn: String,
    val id: String,
    val path: String,
    val lines: Long,
    val text: String,
) : ServerMsg

// The bot of a running turn sums the conversation up to make room, or with `on: false` is done with it; carries no
// `rev`. It writes nothing meanwhile, for a minute or two in a long chat, so a client says what it waits for. It is
// over as well once the bot writes, thinks or takes a new step, or the turn ends; a step taken before may still end
// meanwhile. It is sent again after each snapshot of the turn that comes meanwhile.
@Serializable
data class ServerMsgSummingUp(
    val chat: String,
    val turn: String,
    val on: Boolean,
) : ServerMsg

// `person` is writing in `chat`, or with `on: false` stopped without sending; carries no `rev`, and the others who
// read the chat are sent it. It is sent again every few seconds while they write, so a client shows it for six
// seconds after the last one, and no longer once a message of theirs comes: nothing says that an app was closed
// half way through a sentence. A client that connects is not told who was writing.
@Serializable
data class ServerMsgTyping(
    val chat: String,
    val person: Person,
    val on: Boolean,
) : ServerMsg

// How far `person` has read these chats, on whichever of their devices; only that person is sent it. It carries no
// `rev`, so a client from before it does not wait for a change it cannot read. A client that connects is sent all
// of theirs, after the changes since it was last there; a time earlier than the one it knows changes nothing.
@Serializable
data class ServerMsgChatsRead(
    val person: String,
    val reads: List<ChatRead>,
) : ServerMsg

// A `type` this app does not know yet.
data class ServerMsgUnknown(val tag: String) : ServerMsg

object ServerMsgSerializer : TaggedSerializer<ServerMsg>("ServerMsg", "type", {
    listOf(
        Case("hello", ServerMsgHello::class, ServerMsgHello.serializer()),
        Case("message", ServerMsgMessage::class, ServerMsgMessage.serializer()),
        Case("turn.started", ServerMsgTurnStarted::class, ServerMsgTurnStarted.serializer()),
        Case("delta", ServerMsgDelta::class, ServerMsgDelta.serializer()),
        Case("thought", ServerMsgThought::class, ServerMsgThought.serializer()),
        Case("tool", ServerMsgTool::class, ServerMsgTool.serializer()),
        Case("turn.placed", ServerMsgTurnPlaced::class, ServerMsgTurnPlaced.serializer()),
        Case("turn.snapshot", ServerMsgTurnSnapshot::class, ServerMsgTurnSnapshot.serializer()),
        Case("bot", ServerMsgBot::class, ServerMsgBot.serializer()),
        Case("group", ServerMsgGroup::class, ServerMsgGroup.serializer()),
        Case("group.deleted", ServerMsgGroupDeleted::class, ServerMsgGroupDeleted.serializer()),
        Case("chat", ServerMsgChat::class, ServerMsgChat.serializer()),
        Case("routine", ServerMsgRoutine::class, ServerMsgRoutine.serializer()),
        Case("routine.deleted", ServerMsgRoutineDeleted::class, ServerMsgRoutineDeleted.serializer()),
        Case("bot.unshared", ServerMsgBotUnshared::class, ServerMsgBotUnshared.serializer()),
        Case("card", ServerMsgCard::class, ServerMsgCard.serializer()),
        Case("places", ServerMsgPlaces::class, ServerMsgPlaces.serializer()),
        Case("chats.deleted", ServerMsgChatsDeleted::class, ServerMsgChatsDeleted.serializer()),
        Case("task", ServerMsgTask::class, ServerMsgTask.serializer()),
        Case("task.deleted", ServerMsgTaskDeleted::class, ServerMsgTaskDeleted.serializer()),
        Case("messages.deleted", ServerMsgMessagesDeleted::class, ServerMsgMessagesDeleted.serializer()),
        Case("skill_suggestions.changed", ServerMsgSkillSuggestionsChanged::class, ServerMsgSkillSuggestionsChanged.serializer()),
        Case("instruction_suggestions.changed", ServerMsgInstructionSuggestionsChanged::class, ServerMsgInstructionSuggestionsChanged.serializer()),
        Case("note_suggestions.changed", ServerMsgNoteSuggestionsChanged::class, ServerMsgNoteSuggestionsChanged.serializer()),
        Case("github_repos.changed", ServerMsgGithubReposChanged::class, ServerMsgGithubReposChanged.serializer()),
        Case("behaviour_cases.changed", ServerMsgBehaviourCasesChanged::class, ServerMsgBehaviourCasesChanged.serializer()),
        Case("connections.changed", ServerMsgConnectionsChanged::class, ServerMsgConnectionsChanged.serializer()),
        Case("profile.changed", ServerMsgProfileChanged::class, ServerMsgProfileChanged.serializer()),
        Case("people.changed", ServerMsgPeopleChanged::class, ServerMsgPeopleChanged.serializer()),
        Case("notice_choices.changed", ServerMsgNoticeChoicesChanged::class, ServerMsgNoticeChoicesChanged.serializer()),
        Case("computer", ServerMsgComputer::class, ServerMsgComputer.serializer()),
        Case("plan", ServerMsgPlan::class, ServerMsgPlan.serializer()),
        Case("background", ServerMsgBackground::class, ServerMsgBackground.serializer()),
        Case("goal", ServerMsgGoal::class, ServerMsgGoal.serializer()),
        Case("waiting", ServerMsgWaiting::class, ServerMsgWaiting.serializer()),
        Case("writing", ServerMsgWriting::class, ServerMsgWriting.serializer()),
        Case("summing_up", ServerMsgSummingUp::class, ServerMsgSummingUp.serializer()),
        Case("typing", ServerMsgTyping::class, ServerMsgTyping.serializer()),
        Case("chats.read", ServerMsgChatsRead::class, ServerMsgChatsRead.serializer()),
    )
}, ::ServerMsgUnknown, { (it as? ServerMsgUnknown)?.tag })

// A message of a chat, as saved.
@Serializable
data class ChatMessage(
    val id: String,
    val chat: String,
    val author: Author,
    // Text and tool calls in the order they were written. A person's message has one text part.
    val parts: List<Part>,
    // Unix milliseconds.
    val createdAt: Long,
    // The turn that wrote a bot message; none for a person's message.
    val turn: String? = null,
    // The id the sending client gave a person's message, so it can match its own pending copy.
    val clientNonce: String? = null,
    val status: MessageStatus,
    // Why a turn failed, in words for a person.
    val error: String? = null,
    // The emoji the other side put on the message: the chat's person on a bot's message, the bot on the person's;
    // none when nobody reacted.
    val reaction: String? = null,
    // The bot's message a person's message answers, as it read when they answered.
    val replyTo: Quoted? = null,
    // What happened in the chat, for a message that tells of it rather than says something: a client draws it as a
    // line between the messages. Its text parts say the same in words, for a client that does not know the event.
    val event: ChatEvent? = null,
)

// Who wrote a message.
@Serializable(with = AuthorSerializer::class)
sealed interface Author

@Serializable
data class AuthorPerson(
    val id: String,
    val name: String,
) : Author

@Serializable
data class AuthorBot(
    val id: String,
    val name: String,
) : Author

// The server itself, in a group chat: it says why bots stopped handing work to each other.
@Serializable
data object AuthorSystem : Author

// A `kind` this app does not know yet.
data class AuthorUnknown(val tag: String) : Author

object AuthorSerializer : TaggedSerializer<Author>("Author", "kind", {
    listOf(
        Case("person", AuthorPerson::class, AuthorPerson.serializer()),
        Case("bot", AuthorBot::class, AuthorBot.serializer()),
        Case("system", AuthorSystem::class, AuthorSystem.serializer()),
    )
}, ::AuthorUnknown, { (it as? AuthorUnknown)?.tag })

// A part of a message or of a running turn.
@Serializable(with = PartSerializer::class)
sealed interface Part

@Serializable
data class PartText(
    val text: String,
) : Part

@Serializable
data class PartTool(
    val id: String,
    val name: String,
    val status: ToolStatus,
    // What the bot said it does with the call, in its own words, when it said so.
    val title: String? = null,
    // Why the call failed, in its tool's words and shortened, when it failed and the tool said why.
    val error: String? = null,
) : Part

// What the bot thought before it went on, kept apart from its answer: other bots and search read only the
// `text` parts. Times are milliseconds since the epoch; `endedAt` is missing while the bot still writes it.
@Serializable
data class PartThought(
    val text: String,
    val startedAt: Long,
    val endedAt: Long? = null,
) : Part

// A file sent with the message; `GET /api/files/{id}` gives it.
@Serializable
data class PartFile(
    val id: String,
    val name: String,
    val mime: String,
    val size: Long,
) : Part

// Where a card of the turn shows; the `card` event carries it.
@Serializable
data class PartCard(
    val id: String,
) : Part

// Where a message saved while the turn ran stands in it, by its id: the parts before were there when it came, the
// parts after came later. A client draws the message at that place; one it does not have changes nothing.
@Serializable
data class PartMessage(
    val id: String,
) : Part

// Short answers the bot offers under its reply (`quick_replies`): while its message is the chat's last, each is
// a button that sends those words as the person's next message.
@Serializable
data class PartReplies(
    val options: List<String>,
) : Part

// What the turn did, as the server saw it ([`proof`]), shown as one quiet line under the answer; other bots and
// search do not read it. `more` counts what did not fit.
@Serializable
data class PartProof(
    val items: List<ProofItem>,
    val more: Long? = null,
    val goal: ProofGoal? = null,
) : Part

// A `kind` this app does not know yet.
data class PartUnknown(val tag: String) : Part

object PartSerializer : TaggedSerializer<Part>("Part", "kind", {
    listOf(
        Case("text", PartText::class, PartText.serializer()),
        Case("tool", PartTool::class, PartTool.serializer()),
        Case("thought", PartThought::class, PartThought.serializer()),
        Case("file", PartFile::class, PartFile.serializer()),
        Case("card", PartCard::class, PartCard.serializer()),
        Case("message", PartMessage::class, PartMessage.serializer()),
        Case("replies", PartReplies::class, PartReplies.serializer()),
        Case("proof", PartProof::class, PartProof.serializer()),
    )
}, ::PartUnknown, { (it as? PartUnknown)?.tag })

@Serializable
@JvmInline
value class ToolStatus(val word: String) {
    companion object {
        val Running = ToolStatus("running")
        val Completed = ToolStatus("completed")
        val Failed = ToolStatus("failed")
    }
}

// One thing a turn did.
@Serializable
data class ProofItem(
    val kind: ProofKind,
    val text: String,
)

// The kind of thing a turn did. Each app draws its own mark for it, so the line needs no words of any language.
@Serializable
@JvmInline
value class ProofKind(val word: String) {
    companion object {
        val File = ProofKind("file")
        val Task = ProofKind("task")
        val Routine = ProofKind("routine")
        val Mail = ProofKind("mail")
        val Action = ProofKind("action")
    }
}

// The goal a bot set for work of several steps (`set_goal`), and how its checks stood when the turn ended.
@Serializable
data class ProofGoal(
    // In the bot's words.
    val text: String,
    val checks: List<ProofCheck>,
)

// A check of a goal: something the server can see, as the bot named it (`a task`, `report.md`), and whether it saw it.
@Serializable
data class ProofCheck(
    val kind: ProofKind,
    // What it waits for: a file's path, or nothing when any of its kind will do.
    val text: String? = null,
    val met: Boolean,
)

// How the turn that wrote a message ended. A person's message is always `done`.
@Serializable
@JvmInline
value class MessageStatus(val word: String) {
    companion object {
        val Done = MessageStatus("done")
        val Failed = MessageStatus("failed")
        val Stopped = MessageStatus("stopped")
        val Interrupted = MessageStatus("interrupted")
    }
}

// Another message named by this one: its id and the start of its words.
@Serializable
data class Quoted(
    val id: String,
    val text: String,
)

// Something that happened in a chat, which a client shows as a line between the messages.
@Serializable(with = ChatEventSerializer::class)
sealed interface ChatEvent

// A run of a routine started here; the message holds the run's instructions and is the person's, since the
// person set the routine up. The run's answer is the bot message after it.
@Serializable
data class ChatEventRoutineRun(
    val routine: String,
    val run: String,
    val name: String,
) : ChatEvent

// The chat's bot made, changed or deleted one of its routines.
@Serializable
data class ChatEventRoutine(
    val routine: String,
    val name: String,
    val change: RoutineChange,
) : ChatEvent

// The chat's bot wrote to another bot (`sent`), or another bot wrote to it or answered it. `chat` is where the two
// bots talk, which the person may read.
@Serializable
data class ChatEventBotMessage(
    val bot: String,
    val chat: String,
    val sent: Boolean,
) : ChatEvent

// A `kind` this app does not know yet.
data class ChatEventUnknown(val tag: String) : ChatEvent

object ChatEventSerializer : TaggedSerializer<ChatEvent>("ChatEvent", "kind", {
    listOf(
        Case("routineRun", ChatEventRoutineRun::class, ChatEventRoutineRun.serializer()),
        Case("routine", ChatEventRoutine::class, ChatEventRoutine.serializer()),
        Case("botMessage", ChatEventBotMessage::class, ChatEventBotMessage.serializer()),
    )
}, ::ChatEventUnknown, { (it as? ChatEventUnknown)?.tag })

@Serializable
@JvmInline
value class RoutineChange(val word: String) {
    companion object {
        val Created = RoutineChange("created")
        val Updated = RoutineChange("updated")
        val Deleted = RoutineChange("deleted")
        val Stopped = RoutineChange("stopped")
    }
}

// What a notice is about, for a person to choose which they hear of.
@Serializable
@JvmInline
value class NoticeKind(val word: String) {
    companion object {
        val Question = NoticeKind("question")
        val Approval = NoticeKind("approval")
        val Error = NoticeKind("error")
        val Routine = NoticeKind("routine")
        val Reply = NoticeKind("reply")
    }
}

@Serializable
data class Bot(
    val id: String,
    val name: String,
    // The sidebar group; none for an ungrouped bot. Its owner's folder is told to the owner only; a team space, to
    // everyone who sees the bot.
    val group: String? = null,
    // An emoji or short text drawn as the bot's avatar.
    val avatar: String? = null,
    // The colour under its avatar, `#rrggbb`; without one, clients pick one from its id.
    val color: String? = null,
    // A line saying what the bot does.
    val description: String? = null,
    // Added to the agent's system prompt.
    val instructions: String? = null,
    // The model; the engine's default when none.
    val model: String? = null,
    // How hard the model thinks, one of [`EFFORTS`]; the model's own default when none.
    val effort: String? = null,
    // `claude`, `codezal`, `codex` or `script`.
    val engine: String? = null,
    val archived: Boolean? = null,
    // A second model that looks at a step waiting on the person's yes: `claude` for Claude's small model; none
    // for no reviewer.
    val reviewer: String? = null,
    // Paused by its owner: it starts no turn and runs no routine until resumed.
    val paused: Boolean? = null,
    // The bot has a browser of its own to open pages with, driven by the server.
    val browser: Boolean? = null,
    // The bot has a computer of its own to run commands in, a container the server keeps for it.
    val computer: Boolean? = null,
    // The image its computer is made from, when the owner chose one other than the server's default.
    val computerImage: String? = null,
    // The folder on the server's computer the bot works in, in its owner's own chats; its own folder when none. Given
    // only to the owner.
    val projectDir: String? = null,
    // Folders it reads but changes nothing in, though they lie in a folder it writes in (full paths). Given only to
    // the owner.
    val lockedDirs: List<String>? = null,
    // Whether its agent stays in its folders in its owner's own chats too. Without it a bot with full access reaches
    // the whole computer there, as its owner's own tool; in other people's chats it always stays in its folders.
    val folderOnly: Boolean? = null,
    // The voice its replies are read aloud in, as the reading device names it (macOS `say -v`); none, or one the
    // device does not have, reads in the device's voice for the app's language.
    val voice: String? = null,
    // The document its instructions come from; none when they are written on its page.
    val instructionsDoc: InstructionsDoc? = null,
    // `ask` when the bot asks its person before a step (an approval card), `auto` when its approval model decides
    // first and asks only when in doubt, `plan` when it shows a plan first; none when it has full access.
    val approval: String? = null,
    // What the bot does without asking in `ask` mode: tool names, and `Bash(command words)` for a command.
    val allowRules: List<String>? = null,
    // What the bot always asks about in `ask` mode, even when an allow rule is broader; it wins.
    val askRules: List<String>? = null,
    // What the bot is never let do in `ask` mode: refused without a card, before the other two lists are read.
    val blockRules: List<String>? = null,
    // The server-wide AI account a Claude bot runs on (an id from `GET /api/accounts`); none for the server's own
    // sign-in.
    val account: String? = null,
    // Accounts it moves to, in this order, when its own hits a limit; at most five. `default` names the server's
    // own sign-in.
    val backupAccounts: List<String>? = null,
    // How much of its account's plan is left, in percent, when the bot moves to the next of its backup accounts,
    // rather than waiting for the limit to stop it; none to move only at the limit.
    val backupAtLeft: Long? = null,
    // Where its browser keeps its sign-ins: [`OWN_BROWSER_PROFILE`] for a profile of its own, the id of one of its
    // owner's [`BrowserProfile`]s, or none for the owner's shared profile, which their other bots on it share.
    val browserProfile: String? = null,
    // The person whose bot it is; someone else's for a bot shared with the person.
    val owner: String? = null,
    // Who else may use it, besides the owner.
    val shares: List<BotShare>? = null,
    // The person's assistant, the one bot everyone has: it is not archived, shared or put in a folder, and stays
    // among the pinned.
    val assistant: Boolean? = null,
)

// A document at an address that a bot's instructions come from. The server reads it once a day; text that differs
// from the instructions waits for a yes before the bot follows it, so a change made at the address does not reach
// the bot unseen.
@Serializable
data class InstructionsDoc(
    val url: String,
    // When it was last read, Unix milliseconds; none before the first reading.
    val checkedAt: Long? = null,
    // Why the last reading failed, in English.
    val error: String? = null,
    // The document's text when it differs from the instructions and was neither taken nor turned down.
    val pending: String? = null,
)

// One person a bot is shared with, or everyone on the server when `person` is none.
@Serializable
data class BotShare(
    val person: String? = null,
    val level: ShareLevel,
)

// What a person a bot is shared with may do with it.
@Serializable
@JvmInline
value class ShareLevel(val word: String) {
    companion object {
        val Talk = ShareLevel("talk")
        val Edit = ShareLevel("edit")
    }
}

// A group of bots in the sidebar: one person's folder, or with `kind` a team space (see [`spaces`]).
@Serializable
data class Group(
    val id: String,
    val name: String,
    // Groups are listed by this, smallest first.
    val position: Long,
    // Set on a team space: who sees it and how one gets in. None on a folder.
    val kind: SpaceKind? = null,
    // A space whose members may also change its bots, not only talk with them.
    val membersEdit: Boolean? = null,
    // A space's members, in the order they came in.
    val members: List<String>? = null,
    // Those who asked to join a closed space. The owner and the admins see them all, anyone else only themselves.
    val requests: List<String>? = null,
)

// Who sees a space and how one gets in.
@Serializable
@JvmInline
value class SpaceKind(val word: String) {
    companion object {
        val Open = SpaceKind("open")
        val Closed = SpaceKind("closed")
        val Secret = SpaceKind("secret")
    }
}

@Serializable
data class Chat(
    val id: String,
    val title: String,
    val bot: String,
    // The turn running now, if any.
    val runningTurn: String? = null,
    // Set when another bot writes to `bot` in this chat: that bot. Its messages appear as the writing bot's.
    val fromBot: String? = null,
    // Set for the chat a routine runs in: the routine.
    val routine: String? = null,
    // Set for the chat a task is worked on in: the task. Like a routine's, it is not among the person's own chats.
    val task: String? = null,
    // Set for the chat a meeting's minutes are written in: the meeting. Clients keep such a chat apart from the
    // person's own.
    val meeting: String? = null,
    // Set for a thread's chat: the chat its bot opened the thread from. Clients keep such a chat out of the
    // person's own and show it as a line in that chat; a thread has a running turn while its work goes on.
    val threadOf: String? = null,
    // For a thread's chat: how the thread stands, so a failed or stopped one is not shown as done.
    val threadStatus: ThreadStatus? = null,
    // The message pinned over the chat, one at most.
    val pinned: Quoted? = null,
    // Set for a group chat: who is in it. `bot` is then only the first bot added and means nothing else.
    val group: GroupInfo? = null,
    // An emoji the person put before the chat's name in their list.
    val icon: String? = null,
    // Kept above the person's other chats with the bot.
    val onTop: Boolean? = null,
    // Until when, in milliseconds since the epoch, the chat is out of the list. Clients show it again once the
    // time has passed; the person's next message in it brings it back at once.
    val snoozedUntil: Long? = null,
    // Put away in the archive. The person's next message in it brings it back.
    val archived: Boolean? = null,
    // Whether those the bot is shared with read and write here too. None while the owner has not said, as for the
    // chat of a bot shared before there was a choice: their client asks them once.
    val together: Boolean? = null,
    // For such a shared chat: the person whose chat it is.
    val owner: String? = null,
    // Those the bot is shared with, by id, `*` for everyone on the server: who reads the chat beside its owner when it
    // is `together`, and who would when the owner has not said. Empty for a chat it does not concern.
    val readers: List<String>? = null,
)

// How a thread stands: `running` while its turn works, then `done` with its answer, `failed` with the reason, or
// `stopped` when the person stopped it.
@Serializable
@JvmInline
value class ThreadStatus(val word: String) {
    companion object {
        val Running = ThreadStatus("running")
        val Done = ThreadStatus("done")
        val Failed = ThreadStatus("failed")
        val Stopped = ThreadStatus("stopped")
    }
}

// Who is in a group chat. Members may not be able to see the owner's bots otherwise, so the bots come with what a
// client needs to draw them.
@Serializable
data class GroupInfo(
    // The person who made the chat; only they change who is in it.
    val owner: Person,
    // The bots that answer in it, in the order they were added. Writing `@Name` picks one.
    val bots: List<GroupBot>,
    // The other people in it.
    val people: List<Person>,
    // The connections of the owner's its bots may use while others are in it; everyone in the chat sees which.
    val connections: List<GroupConnection>? = null,
    // What the chat is about, in its owner's words, which every bot of the chat reads with each message. Everyone in
    // the chat sees it.
    val brief: String? = null,
    // Whom a message that names no bot is offered to; every bot when none.
    val route: GroupRoute? = null,
)

@Serializable
data class Person(
    val id: String,
    val name: String,
)

// A bot of a group chat, as much of it as the chat's members may see.
@Serializable
data class GroupBot(
    val id: String,
    val name: String,
    val avatar: String? = null,
    val color: String? = null,
)

// A connection open to a group chat, as much of it as the chat's members may see.
@Serializable
data class GroupConnection(
    val id: String,
    val name: String,
    // The catalog entry it was made from (`gmail`), for its logo.
    val catalog: String? = null,
)

// `PUT /api/chats/{chat}/routing` (the chat's owner): whom a message that names no bot is offered to.
@Serializable
data class GroupRoute(
    val routing: GroupRouting? = null,
    // How many bots are offered one message at most.
    val maxCandidates: Long? = null,
    // The bot that answers when nobody else is chosen; the last of the chat when none.
    val lead: String? = null,
)

// How a group chat's message that names no bot, asks not everyone and replies to no bot finds who is offered it.
@Serializable
@JvmInline
value class GroupRouting(val word: String) {
    companion object {
        val All = GroupRouting("all")
        val Rules = GroupRouting("rules")
        val Model = GroupRouting("model")
    }
}

// A prompt a bot runs on a schedule, in a chat of its own.
@Serializable
data class Routine(
    val id: String,
    val bot: String,
    // The chat its runs write to.
    val chat: String,
    val name: String,
    val prompt: String,
    val schedule: Schedule,
    // An IANA time zone (`Europe/Istanbul`).
    val timezone: String,
    val enabled: Boolean,
    // Unix milliseconds; none when it is off.
    val nextRunAt: Long? = null,
    val lastRunAt: Long? = null,
    // What runs after its own prompt, in order.
    val steps: List<RoutineStep>? = null,
    val settings: RoutineSettings? = null,
    // The secret part of the address that starts a run from outside (`POST /api/hooks/routines/{id}/{token}`);
    // none when it has no such address. Only its owner is sent it.
    val webhook: String? = null,
    // Where its boxes sit on the flow view, by box: `start`, `prompt` and each step's id. Only the view reads it;
    // a box missing from it is placed after the one before.
    val layout: Map<String, FlowPoint>? = null,
    // Notes written on its flow view for people; its bot and runs never read them.
    val notes: List<FlowNote>? = null,
    // Whether this is what follows the person's work, which one switch turns on (`EditMemorySettings::work_finder`).
    // The person never made a routine, so apps show it as their assistant's doing and leave it out of the routines.
    val followsWork: Boolean? = null,
    // When it last looked over the person's work and finished, at its time or when asked, Unix milliseconds; only for
    // the one that follows it. `last_run_at` holds its times alone.
    val lookedAt: Long? = null,
)

// When a routine runs, read in the routine's time zone. Times are `HH:MM`; days are 0 (Sunday) to 6.
@Serializable(with = ScheduleSerializer::class)
sealed interface Schedule

// Every hour at this minute.
@Serializable
data class ScheduleHourly(
    val minute: Long,
) : Schedule

@Serializable
data class ScheduleDaily(
    val time: String,
) : Schedule

// Monday to Friday.
@Serializable
data class ScheduleWeekdays(
    val time: String,
) : Schedule

@Serializable
data class ScheduleWeekly(
    val days: List<Long>,
    val time: String,
) : Schedule

// Every `weeks` weeks (2 to 4) on these days: the week that holds `from` (`2027-01-04`) runs, then every
// `weeks`th week after it and before it.
@Serializable
data class ScheduleWeeks(
    val weeks: Long,
    val days: List<Long>,
    val time: String,
    val from: String,
) : Schedule

// On this day of the month; a month without it is skipped.
@Serializable
data class ScheduleMonthly(
    val day: Long,
    val time: String,
) : Schedule

// Every this many minutes (5 at least) from the last run. With `days`, only on those weekdays (0 = Sunday); with
// `from` and `to` (`HH:MM`), only between those local times, both included. A run that would fall outside waits
// for the window to open.
@Serializable
data class ScheduleInterval(
    val minutes: Long,
    val days: List<Long>? = null,
    val from: String? = null,
    val to: String? = null,
) : Schedule

// A five-field cron expression (`0 9 * * 1-5`).
@Serializable
data class ScheduleCron(
    val expr: String,
) : Schedule

// Once, at this date and time (`2027-01-31T09:00`); it does not run again.
@Serializable
data class ScheduleOnce(
    val at: String,
) : Schedule

// Never on its own: only when started by hand, by its address or by what starts it (a mail, a message).
@Serializable
data object ScheduleManual : Schedule

// A `type` this app does not know yet.
data class ScheduleUnknown(val tag: String) : Schedule

object ScheduleSerializer : TaggedSerializer<Schedule>("Schedule", "type", {
    listOf(
        Case("hourly", ScheduleHourly::class, ScheduleHourly.serializer()),
        Case("daily", ScheduleDaily::class, ScheduleDaily.serializer()),
        Case("weekdays", ScheduleWeekdays::class, ScheduleWeekdays.serializer()),
        Case("weekly", ScheduleWeekly::class, ScheduleWeekly.serializer()),
        Case("weeks", ScheduleWeeks::class, ScheduleWeeks.serializer()),
        Case("monthly", ScheduleMonthly::class, ScheduleMonthly.serializer()),
        Case("interval", ScheduleInterval::class, ScheduleInterval.serializer()),
        Case("cron", ScheduleCron::class, ScheduleCron.serializer()),
        Case("once", ScheduleOnce::class, ScheduleOnce.serializer()),
        Case("manual", ScheduleManual::class, ScheduleManual.serializer()),
    )
}, ::ScheduleUnknown, { (it as? ScheduleUnknown)?.tag })

// One step of a routine after its own prompt. A route (`next`, `onError`, `onReject`) names a step's id, or for
// `next` `end`; none goes on to the step after it. A route to the step itself or one before it goes back, at most
// [`routine_parts::BACKS_MAX`] times a run.
@Serializable
data class RoutineStep(
    val id: String,
    val kind: StepKind,
    // An agent step's instruction.
    val prompt: String? = null,
    // The bot an agent step asks; none is the routine's own.
    val bot: String? = null,
    // A notify step's words.
    val text: String? = null,
    // Whether a notify step adds what the step before gave.
    val withBefore: Boolean? = null,
    val `when`: StepWhen? = null,
    // Where the run goes after the step ends well.
    val next: String? = null,
    // Where the run goes when an agent, fetch or extract step fails ("olmazsa"); none ends the run failed.
    val onError: String? = null,
    // A fetch step's address: https, with `{{name}}` only after the host.
    val url: String? = null,
    // An extract step's values, one `name=path` a line; the path's keys and list places are joined by dots.
    val fields: String? = null,
    // How long a wait step waits.
    val minutes: Long? = null,
    // What an approval step asks.
    val question: String? = null,
    // How many days an approval step waits for an answer before the run stops.
    val days: Long? = null,
    // Where the run goes when an approval is turned down; none stops the run.
    val onReject: String? = null,
    // A command step's shell command, up to 4000 characters. `{{name}}` stands for the run's input of that name
    // and is handed over as an environment variable, never pasted into the command.
    val command: String? = null,
    // How many seconds a command step may run before it is killed, 1 to 600; none is 60.
    val timeoutSeconds: Long? = null,
    // The model an agent step on the routine's own bot runs on; none is the routine's, else the bot's.
    val model: String? = null,
    // What a wait step waits for besides time; none waits `minutes`. It waits `days` at most, then the run stops.
    val on: WaitOn? = null,
    // Which events a wait step takes, as a trigger's filter reads (`{{name}}` standing for an input): a call's JSON
    // fields, a mail's `from`, `to`, `subject` and `text`, a reply's `text`.
    val filter: String? = null,
)

// What a step of a routine is.
@Serializable
@JvmInline
value class StepKind(val word: String) {
    companion object {
        val Agent = StepKind("agent")
        val Notify = StepKind("notify")
        val Fetch = StepKind("fetch")
        val Extract = StepKind("extract")
        val Wait = StepKind("wait")
        val Approval = StepKind("approval")
        val Command = StepKind("command")
    }
}

// A step runs only when what reached it has (or, with `absent`, lacks) these words, passes `filter`, and when the
// bot's model answers `ask` with yes. The words and the filter are looked at without a bot; any part may be left
// empty, but not all.
@Serializable
data class StepWhen(
    val contains: String? = null,
    // A trigger's filter over the fields of the JSON that reached the step (`status=open`, `total>100`), `{{name}}`
    // standing for an input.
    val filter: String? = null,
    // The step `otherwise: goto` goes to.
    val goto: String? = null,
    // A yes/no question a model judges on what reached the step (and on the words the run was given), up to 500
    // characters. No means the step does not run.
    val ask: String? = null,
    val absent: Boolean? = null,
    val otherwise: Otherwise? = null,
)

// What a step's condition does when it does not hold.
@Serializable
@JvmInline
value class Otherwise(val word: String) {
    companion object {
        val Skip = Otherwise("skip")
        val End = Otherwise("end")
        val Goto = Otherwise("goto")
    }
}

// What a wait step waits for, besides time.
@Serializable
@JvmInline
value class WaitOn(val word: String) {
    companion object {
        val Webhook = WaitOn("webhook")
        val Mail = WaitOn("mail")
        val Reply = WaitOn("reply")
    }
}

// How a routine runs, besides what and when.
@Serializable
data class RoutineSettings(
    // The last day it runs on (`2026-12-31`), in its time zone; none runs on.
    val endsOn: String? = null,
    val inputs: List<RoutineInput>? = null,
    val missed: Missed? = null,
    // Each run is given what the last run that ended well reported, to say what changed.
    val carryReport: Boolean? = null,
    // It also runs once each time the server starts.
    val onStartup: Boolean? = null,
    // The model its runs use; none is the bot's.
    val model: String? = null,
    // A page whose change is what a run at its time waits for: an unchanged page skips the run.
    val watchUrl: String? = null,
    // A tool of one of the person's connections, called with no AI at each of its times like `watch_url` is read:
    // a run goes only when its answer changed since the last. Only a tool that reads; not with `watch_url`.
    val watchTool: WatchedTool? = null,
    // An address read with no AI before a run at its time: when it cannot be read, or its text lacks
    // `check_holds`, the time is skipped and no AI is spent.
    val checkUrl: String? = null,
    // Words the checked page must hold, without regard to case, for the run to go; none: only that it reads. When the
    // page answers JSON and every line is a condition of a trigger's filter (`price<100`, `status=open`), they are
    // read over its fields instead.
    val checkHolds: String? = null,
    // A table of the person's read with no AI before a run at its time: unless a row of it passes the filter (any
    // row, with none), the time is skipped and no AI is spent. With `check_url` too, both must let the run go.
    val checkTable: TableTrigger? = null,
    // A file or folder in the bot's own folder, by its path there, checked with no AI before a run at its time: the
    // time is skipped unless it is there and not empty (a folder with something in it).
    val checkFile: String? = null,
    // What must have arrived since the routine's last run for a run at its time to go: `mail` (to its bot's
    // address), `whatsapp` (a message to the person's linked account), either one; none: nothing is waited for.
    val checkArrived: List<String>? = null,
    // When the page or table checked first holds a time back, it is looked at again this many minutes later (5 to
    // 180), for up to 12 hours after the time, before the next time comes; none: the time is skipped.
    val checkAgainMinutes: Long? = null,
    // Its runs only look and report: every step of its bot that would change something is refused.
    val reportOnly: Boolean? = null,
    // A time when every AI account of its bot waits for its limit to reset is skipped, rather than run once one
    // may answer again.
    val skipAtLimit: Boolean? = null,
    // The secret its webhook's sender signs calls with (GitHub, Stripe, Standard Webhooks or a plain HMAC-SHA256 of
    // the body): a call whose signature does not hold is refused. None: the address alone lets a call in.
    val hookSecret: String? = null,
    // Which webhook calls start a run, as a trigger's filter reads (`action=opened`, `amount>500`, one condition a line), over the
    // fields of a JSON body by their dotted path (`pull_request.base.ref`), or `body` for a body of plain words. A
    // call it turns away is answered and runs nothing. None: every call runs.
    val hookFilter: String? = null,
    // A channel its answers also go to, of a chat app its bot is connected to; tried again for a while when the
    // app does not take them.
    val sendTo: ResultPlace? = null,
    // Where its runs write: always the bot's main chat, which a model of its own or looking only holds while a
    // run goes on.
    val runIn: RunPlace? = null,
    // It also runs for each new mail that passes the filter: in its owner's connected Gmail or Outlook inbox, or to
    // the bot's own address.
    val email: EmailTrigger? = null,
    // It also runs for each row the person adds or changes in one of their tables (a bot's own writes do not).
    val table: TableTrigger? = null,
    // It also runs for each new top-level message in a channel of the person's paired Slack workspace.
    val slack: SlackTrigger? = null,
    // It also runs for each new message in a Microsoft Teams channel the bot's Teams app reads.
    val teams: TeamsTrigger? = null,
    // It also runs for each new message in a Telegram group its bot's Telegram bot is in.
    val telegram: TelegramTrigger? = null,
    // It also runs shortly before or after an event of the person's primary Google Calendar.
    val calendar: CalendarTrigger? = null,
    // It also runs when a chat one of the person's WhatsApp links reads goes quiet after new messages.
    val whatsapp: WhatsAppTrigger? = null,
    // A call to its web address is posted in its chat as its bot's message, as it came, with no AI and no run of
    // the prompt: for a sender whose words are the message (an alert, a form).
    val hookPost: Boolean? = null,
    // A call to its web address that repeats an alert is held back rather than run: one whose alert a run still goes
    // on or a call waits in line with, and one whose alert woke the routine three times in a day.
    val holdRepeats: Boolean? = null,
    // More checks made with no AI before a run at its time, all of which must hold (at most
    // [`routine_parts::CHECKS_MAX`]); with the `check_*` fields, those must hold too.
    val checks: List<RoutineCheck>? = null,
    // Written in its chat with no AI when a time is skipped because a check held it back, after the last look; none
    // says nothing.
    val otherwise: String? = null,
    // Before a run that something from outside started (a call, a mail, a message, a watched page), a small model
    // is asked whether it brings anything new to do; when it says no, the run is skipped with its reason.
    val gate: Boolean? = null,
)

// A value the routine's prompt and steps name as `{{name}}`; a run started by hand may give another.
@Serializable
data class RoutineInput(
    val name: String,
    val value: String? = null,
)

// What a routine does when its time came while the server was off.
@Serializable
@JvmInline
value class Missed(val word: String) {
    companion object {
        val Run = Missed("run")
        val Skip = Missed("skip")
    }
}

// A connection's tool whose answer a routine watches (`RoutineSettings.watch_tool`).
@Serializable
data class WatchedTool(
    // The connection's name as the bots know it (its slug).
    val connection: String,
    val tool: String,
    // What it is called with: a JSON object as text, or empty for none.
    val arguments: String? = null,
)

// A table row as the trigger: the filter's fields are the table's column names.
@Serializable
data class TableTrigger(
    // The table's id.
    val table: String,
    val filter: String? = null,
)

// A channel of a chat app a routine's answers go to.
@Serializable
data class ResultPlace(
    // `slack`, `discord` or `teams`.
    val app: String,
    // The channel's id there (Slack `C0123…`, a Discord channel's number, a Teams conversation id).
    val channel: String,
)

// Where a routine's runs write. Every run writes in the bot's main chat with the person, where they read it with the
// rest; `own` and `each` (the routine's own chat, a new chat for each run) are what older apps may still send, and
// the server takes them as `chat`.
@Serializable
@JvmInline
value class RunPlace(val word: String) {
    companion object {
        val Chat = RunPlace("chat")
        val Own = RunPlace("own")
        val Each = RunPlace("each")
    }
}

// A filter is one condition a line, all of which must hold: `field=value` (the same, without regard to case),
// `field!=value`, `field~=text` (holds the text) or `field` alone (is not empty). Empty means always.
// Mail's fields are `from`, `to`, `subject` and `text`.
@Serializable
data class EmailTrigger(
    val filter: String? = null,
    // Mail to the bot's own address, not to the person's Gmail inbox: no Gmail connection is needed, and a mail
    // starts its run as it arrives.
    val own: Boolean? = null,
    // Mail in the inbox of the person's connected Outlook, not of their Gmail. Means nothing with `own`.
    val outlook: Boolean? = null,
)

// A Slack message as the trigger. The filter's fields are `from`, `text` and, for a reaction, `emoji` (its name,
// such as `white_check_mark`).
@Serializable
data class SlackTrigger(
    // The channel's id: `C…` for a channel, `G…` for a private one.
    val channel: String,
    val filter: String? = null,
    // It also runs when someone adds a reaction to a message of the channel; `from` is who reacted and `text` the
    // message. The Slack app needs the `reaction_added` event and the `reactions:read` permission.
    val reactions: Boolean? = null,
)

// A Teams channel's message as the trigger. The filter's fields are `from` and `text`. Teams gives an app only the
// messages that mention it, unless its manifest asks for a team's channel messages (`ChannelMessage.Read.Group`).
@Serializable
data class TeamsTrigger(
    // The channel's conversation id, as Teams gives it (`19:…@thread.tacv2`); a reply in one of its threads counts.
    val channel: String,
    val filter: String? = null,
)

// A Telegram group's message as the trigger, read by the Telegram bot the routine's own bot is connected to. The
// filter's fields are `from` (the sender's name, `@username` or number), `chat` (the group's title) and `text`.
// Telegram gives a bot only the messages that speak to it, unless its privacy mode is off or it is an admin there.
@Serializable
data class TelegramTrigger(
    // The group: its number (`-100…`), or a public group's `@username`. Always named, since anyone may add a
    // Telegram bot to a group of theirs, and its messages would then start runs.
    val chat: String,
    val filter: String? = null,
)

// A calendar event as the trigger. The filter's fields are `title`, `guest`, `organizer` and `description`.
@Serializable
data class CalendarTrigger(
    val `when`: CalendarWhen? = null,
    // How many minutes before the start or after the end, 0 to 1440.
    val minutes: Long? = null,
    val filter: String? = null,
)

// Whether a calendar trigger runs before an event starts or after it ends.
@Serializable
@JvmInline
value class CalendarWhen(val word: String) {
    companion object {
        val Before = CalendarWhen("before")
        val After = CalendarWhen("after")
    }
}

// New WhatsApp messages as the trigger: a run starts once a chat the link reads has been quiet for `wait` seconds
// after them (at once with none), and is given the messages that came since its last run for that chat. The filter's
// fields are `from` (the sender's number or name), `chat` (the chat's number, address or name) and `text`.
@Serializable
data class WhatsAppTrigger(
    // The link's id.
    val link: String,
    // One chat (a number, or a group's address ending `@g.us`); none for every direct chat the link reads. A group
    // starts a run only when it is named here.
    val chat: String? = null,
    val filter: String? = null,
    // The run may answer the direct chat that started it without the person pressing Send, at most a few messages an
    // hour; anything else it writes waits as a draft. Never a group.
    val answer: Boolean? = null,
    // How long a chat stays quiet before its new messages start a run, in seconds, at most
    // [`WHATSAPP_WAIT_MAX`]. People write in bursts, so waiting gives one run the whole of what was said; 0 starts a run
    // for each message as it comes, the next ones following once the run before is done.
    val wait: Long? = null,
)

// A check made with no AI before a run at its time. With `absent` it holds when what it looks for is not there
// (not for a number). With `ask`, a small model also answers this yes/no question on what it found.
@Serializable
data class RoutineCheck(
    val kind: CheckKind,
    val absent: Boolean? = null,
    // A page's or a number's address (https).
    val url: String? = null,
    // A tool's, or a number's when it reads one from a tool.
    val tool: WatchedTool? = null,
    // A table's id.
    val table: String? = null,
    // A trigger's filter over what it found: a table's columns, a mail's `from`, `to`, `subject` and `text`, a
    // message's `from`, `chat` and `text`, a JSON answer's fields.
    val filter: String? = null,
    // Words what it found must hold, without regard to case.
    val contains: String? = null,
    // A file's path in the bot's folder, or a pattern over the paths in it.
    val path: String? = null,
    // How many files must match a file check's path, 1 to 1000; none is one.
    val min: Long? = null,
    // How far back a mail or message counts, in hours (1 to 720); none: since the routine's last run. For a file,
    // how recently it changed; none: at any time.
    val hours: Long? = null,
    val number: NumberRule? = null,
    // A command check's shell command.
    val command: String? = null,
    // A yes/no question a small model answers on what the check found, up to 500 characters.
    val ask: String? = null,
)

// What a check before a run looks at.
@Serializable
@JvmInline
value class CheckKind(val word: String) {
    companion object {
        val Page = CheckKind("page")
        val Tool = CheckKind("tool")
        val Table = CheckKind("table")
        val File = CheckKind("file")
        val Mail = CheckKind("mail")
        val Whatsapp = CheckKind("whatsapp")
        val Number = CheckKind("number")
        val Command = CheckKind("command")
    }
}

// How a check reads a number and when it holds. The number is found at `path` in a JSON answer (`data.price`), or
// after the words `after`, or else it is the first number in the text; `1.234,5` and `1,234.5` both read.
@Serializable
data class NumberRule(
    val path: String? = null,
    val after: String? = null,
    // It holds when the number is above this.
    val above: Double? = null,
    // It holds when the number is below this.
    val below: Double? = null,
    // It holds when the number is more than this many percent away from the average of the last `readings`
    // readings at the routine's times (either way).
    val away: Double? = null,
    // How many readings the average is over, [`READINGS_MIN`] to [`READINGS_MAX`]; none is 10.
    val readings: Long? = null,
)

// A spot on a routine's flow view, in points from its top left.
@Serializable
data class FlowPoint(
    val x: Long,
    val y: Long,
)

// A note on a routine's flow view, to say what the routine is for or how its parts fit.
@Serializable
data class FlowNote(
    val id: String,
    val x: Long,
    val y: Long,
    val w: Long,
    val h: Long,
    val text: String? = null,
    val color: NoteColor? = null,
)

@Serializable
@JvmInline
value class NoteColor(val word: String) {
    companion object {
        val Yellow = NoteColor("yellow")
        val Orange = NoteColor("orange")
        val Pink = NoteColor("pink")
        val Blue = NoteColor("blue")
        val Green = NoteColor("green")
        val Purple = NoteColor("purple")
    }
}

// A card a bot shows in a chat during a turn: questions or a form it waits on, or a status it keeps up to date.
// Only the agent's own words are in it; the apps write the fixed labels (Send, Skip) in their language.
@Serializable
data class Card(
    val id: String,
    val chat: String,
    val turn: String,
    val bot: String,
    val spec: CardSpec,
    val state: CardState,
    // What the person gave, once answered. A secret answer is never here.
    val answer: CardAnswer? = null,
    // Unix milliseconds.
    val createdAt: Long,
    val answeredAt: Long? = null,
    // The bot's reviewer's line on an approval card: something the person may want to look at before answering.
    val review: String? = null,
    // The chat the card shows and waits in when not `chat`: a bot asked it while answering another bot, in a chat the
    // person does not read, so it shows where the asking bot wrote from. Words written there answer it.
    val shownIn: String? = null,
    // The server asked it itself, before it acts for the chat's owner (a change of a bot, a mail, a saved password):
    // in a chat others read too, only the owner answers it.
    val byServer: Boolean? = null,
)

@Serializable(with = CardSpecSerializer::class)
sealed interface CardSpec

// One to three questions; each is answered by choosing among its options or, without options, in words.
@Serializable
data class CardSpecQuestion(
    val questions: List<CardQuestion>,
) : CardSpec

@Serializable
data class CardSpecForm(
    val title: String,
    val fields: List<FormField>,
    // The send button's label; the app's own when none.
    val submit: String? = null,
    // A line adding up number fields as they are filled in.
    val total: FormTotal? = null,
) : CardSpec

// What the bot is doing; nothing to answer.
@Serializable
data class CardSpecStatus(
    val title: String,
    val text: String? = null,
    val progress: StatusProgress,
) : CardSpec

// A page the bot made (an HTML file in its folder), to open in a browser and keep among the person's apps.
// Nothing to answer.
@Serializable
data class CardSpecPage(
    val title: String,
    // The app it is ([`PageApp::id`]), saved among the person's apps or not yet.
    val app: String,
    // Where the page opens, a path on the server ([`PageApp::link`]).
    val link: String,
) : CardSpec

// Headline numbers side by side, each with what it counts and how it moved. Nothing to answer.
@Serializable
data class CardSpecStats(
    val title: String? = null,
    val stats: List<CardStat>,
) : CardSpec

// Bars or lines over a few labels: one value per label in each series. Nothing to answer.
@Serializable
data class CardSpecChart(
    val title: String,
    val chart: ChartKind? = null,
    // What runs along the bottom, in order.
    val labels: List<String>,
    val series: List<ChartSeries>,
    // What the values count (`TL`, `kWh`, `%`), written after them.
    val unit: String? = null,
) : CardSpec

// A day's events on its hours. Nothing to answer.
@Serializable
data class CardSpecTimeline(
    val title: String,
    // The day, `YYYY-MM-DD`, when it is not today.
    val day: String? = null,
    // In the order they start.
    val events: List<TimelineEvent>,
) : CardSpec

// Things to choose among: products, places, payments, options side by side ([`items`]). Nothing to answer; a
// press on a choice or a button sends the person's message.
@Serializable
data class CardSpecItems(
    val title: String? = null,
    val layout: ItemsLayout? = null,
    val items: List<CardItem>,
    val total: ItemsTotal? = null,
    // Up to two buttons for the whole card, such as `Buy all`; a press sends [`items::card_action_words`].
    val actions: List<String>? = null,
) : CardSpec

// A service the bot needs and the person has not connected: the catalog entry's id ([`CatalogConnection::id`])
// and name, and what the bot needs it for in its words. Its button opens the service's page in the app. Nothing to
// answer; once the person connects it and the bot may use it, the bot is woken to go on and `connected` is set.
@Serializable
data class CardSpecConnect(
    val service: String,
    val name: String,
    val why: String,
    val connected: Boolean? = null,
) : CardSpec

// A `kind` this app does not know yet.
data class CardSpecUnknown(val tag: String) : CardSpec

object CardSpecSerializer : TaggedSerializer<CardSpec>("CardSpec", "kind", {
    listOf(
        Case("question", CardSpecQuestion::class, CardSpecQuestion.serializer()),
        Case("form", CardSpecForm::class, CardSpecForm.serializer()),
        Case("status", CardSpecStatus::class, CardSpecStatus.serializer()),
        Case("page", CardSpecPage::class, CardSpecPage.serializer()),
        Case("stats", CardSpecStats::class, CardSpecStats.serializer()),
        Case("chart", CardSpecChart::class, CardSpecChart.serializer()),
        Case("timeline", CardSpecTimeline::class, CardSpecTimeline.serializer()),
        Case("items", CardSpecItems::class, CardSpecItems.serializer()),
        Case("connect", CardSpecConnect::class, CardSpecConnect.serializer()),
    )
}, ::CardSpecUnknown, { (it as? CardSpecUnknown)?.tag })

@Serializable
data class CardQuestion(
    val id: String,
    val question: String,
    val detail: String? = null,
    // None: answered in words.
    val options: List<CardOption>? = null,
    // More than one option may be chosen.
    val multiple: Boolean? = null,
    // The answer is shown masked and kept only by the bot (a one-time code). The app asks it in place of the
    // message field.
    val secret: Boolean? = null,
)

@Serializable
data class CardOption(
    val id: String,
    val label: String,
    val description: String? = null,
)

@Serializable
data class FormField(
    val id: String,
    val kind: FieldKind,
    val label: String,
    val required: Boolean? = null,
    val placeholder: String? = null,
    // The choices of a `select`.
    val options: List<String>? = null,
    // Filled in when the form shows.
    val value: String? = null,
    // A password: written masked, never shown back, and kept by the server only. Only forms the server asks
    // itself have one (a site's sign-in); an app that does not know it shows a plain field.
    val secret: Boolean? = null,
    // A counter's bounds.
    val min: Long? = null,
    val max: Long? = null,
)

@Serializable
@JvmInline
value class FieldKind(val word: String) {
    companion object {
        val Text = FieldKind("text")
        val Textarea = FieldKind("textarea")
        val Select = FieldKind("select")
        val Date = FieldKind("date")
        val Number = FieldKind("number")
        val Checkbox = FieldKind("checkbox")
        val Counter = FieldKind("counter")
    }
}

// A form's line that adds up its number fields as they are filled in.
@Serializable
data class FormTotal(
    val label: String,
    // The ids of the number fields it adds.
    val of: List<String>,
)

@Serializable
@JvmInline
value class StatusProgress(val word: String) {
    companion object {
        val Working = StatusProgress("working")
        val Done = StatusProgress("done")
        val Failed = StatusProgress("failed")
    }
}

@Serializable
data class CardStat(
    val label: String,
    // As it is shown: `1.284`, `₺12.500`, `%94`.
    val value: String,
    // How it moved, as it is shown: `+12%`, `-3`.
    val delta: String? = null,
    val trend: Trend? = null,
    // A line under it: the period, the source.
    val caption: String? = null,
)

// Which way a number moved; up is not always good, so the app colours only the arrow.
@Serializable
@JvmInline
value class Trend(val word: String) {
    companion object {
        val Up = Trend("up")
        val Down = Trend("down")
        val Flat = Trend("flat")
    }
}

@Serializable
@JvmInline
value class ChartKind(val word: String) {
    companion object {
        val Bar = ChartKind("bar")
        val Line = ChartKind("line")
        val Donut = ChartKind("donut")
    }
}

@Serializable
data class ChartSeries(
    val label: String,
    // One for each label; none where there is no value.
    val values: List<Double?>,
    // One of the chart colours (`blue`, `orange`, `aqua`, `yellow`, `magenta`, `green`, `violet`, `red`), given by
    // the server so every app paints a chart alike.
    val color: String,
    // A donut's slices: one chart colour for each label, given by the server.
    val colors: List<String>? = null,
)

@Serializable
data class TimelineEvent(
    val label: String,
    // `HH:MM`.
    val start: String,
    // `HH:MM`, after `start`; none for a moment.
    val end: String? = null,
    val detail: String? = null,
    // One of the chart colours, as for [`ChartSeries::color`].
    val color: String,
)

// How the things are laid out.
@Serializable
@JvmInline
value class ItemsLayout(val word: String) {
    companion object {
        val Cards = ItemsLayout("cards")
        val List = ItemsLayout("list")
    }
}

// One thing on an items card.
@Serializable
data class CardItem(
    val title: String,
    // A line under the title: the kind of thing, the place, the seller.
    val subtitle: String? = null,
    // A few short lines more: a date and a card, opening hours, what it is good for.
    val lines: List<String>? = null,
    // The price as it is shown (`$49`, `₺1.250`).
    val price: String? = null,
    // The price before, drawn struck through.
    val was: String? = null,
    // A short tag over it: `Deal`, `My pick`.
    val badge: String? = null,
    // Out of 5.
    val rating: Double? = null,
    // A picture: the path of a file in the bot's folders, as it wrote it; the app fetches it as it does a file a
    // reply names (`GET /api/chats/{chat}/file`).
    val image: String? = null,
    // An `https` address the person opens in their browser.
    val link: String? = null,
    // Short choices to press, such as the times a table is free; a press sends [`CardItem::choice_words`].
    val choices: List<String>? = null,
    // Up to two buttons, such as `Reserve` or `Add to list`; a press sends [`CardItem::action_words`].
    val actions: List<String>? = null,
)

// The line under an items card: what the things come to together.
@Serializable
data class ItemsTotal(
    val label: String,
    // As it is shown.
    val value: String,
    // A line under it: the savings, what is left out.
    val note: String? = null,
)

@Serializable
@JvmInline
value class CardState(val word: String) {
    companion object {
        val Answered = CardState("answered")
        val Pending = CardState("pending")
        val Skipped = CardState("skipped")
        val Expired = CardState("expired")
        val Shown = CardState("shown")
    }
}

// What the person gave: the values of each question or field, or words written in the chat instead.
@Serializable
data class CardAnswer(
    val values: List<CardValue>? = null,
    // Written in the chat while the card waited.
    val text: String? = null,
)

// The answer to one question or field: the ids of the chosen options, or the one text written.
@Serializable
data class CardValue(
    val id: String,
    val values: List<String>,
)

// Where one person keeps a bot in their sidebar: pinned among the large faces at the top or not, and its order
// there or in its section. It is that person's alone; the bot's group is its owner's and is on the bot.
@Serializable
data class BotPlace(
    val bot: String,
    val pinned: Boolean? = null,
    // Bots are listed by this, smallest first.
    val position: Long? = null,
)

// A task of the person's board (`GET /api/tasks`), with its comments oldest first. Named `BoardTask` in the
// schema, since Swift's own `Task` runs async work.
@Serializable
data class BoardTask(
    val id: String,
    // Shown as #12; each person's board counts from 1.
    val number: Long,
    val title: String,
    val description: String? = null,
    val status: TaskStatus,
    val priority: TaskPriority,
    // The bot it is given to.
    val bot: String? = null,
    // The chat its bot works on it in, once started.
    val chat: String? = null,
    // Its place in its column, smallest first.
    val position: Double,
    val labels: List<String>? = null,
    // The bot that opened it; none when the person did.
    val createdByBot: String? = null,
    // The task it is part of.
    val parent: String? = null,
    // The tasks it waits for: its bot starts on it by itself once all of them are done.
    val needs: List<String>? = null,
    val comments: List<TaskComment>? = null,
    // The checks last run on its bot's work, with the output of a failed one cut short.
    val check: TaskCheckRun? = null,
    // The GitHub issue it came from.
    val issue: TaskIssue? = null,
    // The branch and folder of its own its bot works in, when its bot is set to.
    val worktree: TaskWorktree? = null,
    val createdAt: Long,
    val updatedAt: Long,
)

// Where a task stands; the board has a column for each but `WontDo`, which folds under `Done`.
@Serializable
@JvmInline
value class TaskStatus(val word: String) {
    companion object {
        val Todo = TaskStatus("todo")
        val InProgress = TaskStatus("in_progress")
        val InReview = TaskStatus("in_review")
        val Blocked = TaskStatus("blocked")
        val Done = TaskStatus("done")
        val WontDo = TaskStatus("wont_do")
    }
}

@Serializable
@JvmInline
value class TaskPriority(val word: String) {
    companion object {
        val Low = TaskPriority("low")
        val Normal = TaskPriority("normal")
        val High = TaskPriority("high")
        val Urgent = TaskPriority("urgent")
    }
}

@Serializable
data class TaskComment(
    val id: String,
    // The bot that wrote it; none for the person.
    val bot: String? = null,
    // Neither wrote it: it tells what happened on GitHub to the task's issue.
    val github: Boolean? = null,
    val text: String,
    val createdAt: Long,
)

// The checks run once for a task.
@Serializable
data class TaskCheckRun(
    val id: String,
    val state: CheckState,
    val by: CheckedBy,
    // How many times the bot had been sent back to mend its work by then.
    val fix: Long? = null,
    val at: Long,
    val endedAt: Long? = null,
    // The commit the project was on, where it is a git repository.
    val base: String? = null,
    // A digest of what was changed since that commit, the same for the same changes; none without changes.
    val changes: String? = null,
    val note: String? = null,
    val results: List<CheckResult>? = null,
    // When the person moved the task on though the checks had not passed.
    val overriddenAt: Long? = null,
)

@Serializable
@JvmInline
value class CheckState(val word: String) {
    companion object {
        val Running = CheckState("running")
        val Passed = CheckState("passed")
        val Failed = CheckState("failed")
        val Stopped = CheckState("stopped")
        val CouldNotRun = CheckState("could_not_run")
    }
}

// What had the checks run.
@Serializable
@JvmInline
value class CheckedBy(val word: String) {
    companion object {
        val Done = CheckedBy("done")
        val Bot = CheckedBy("bot")
        val Person = CheckedBy("person")
    }
}

// What one command gave.
@Serializable
data class CheckResult(
    val command: String,
    // None when it was ended from outside: it took too long, or a signal ended it.
    val code: Long? = null,
    val timedOut: Boolean? = null,
    val ms: Long,
    // The end of what it printed.
    val output: String? = null,
)

// The issue a task came from, with the pull requests that name it.
@Serializable
data class TaskIssue(
    // `owner/name`.
    val repo: String,
    val number: Long,
    val url: String,
    val open: Boolean,
    val pulls: List<TaskPull>? = null,
    // Whether the issue was told that the task is done.
    val report: IssueReport? = null,
    // Why it was not yet.
    val reportError: String? = null,
)

@Serializable
data class TaskPull(
    val number: Long,
    val title: String,
    val url: String,
    val branch: String,
    val state: PullState,
    val draft: Boolean? = null,
)

@Serializable
@JvmInline
value class PullState(val word: String) {
    companion object {
        val Open = PullState("open")
        val Closed = PullState("closed")
        val Merged = PullState("merged")
    }
}

@Serializable
@JvmInline
value class IssueReport(val word: String) {
    companion object {
        val None = IssueReport("none")
        val Waiting = IssueReport("waiting")
        val Sent = IssueReport("sent")
        val GaveUp = IssueReport("gave_up")
    }
}

// Where a task's work is kept apart from the project's own folder.
@Serializable
data class TaskWorktree(
    val state: WorktreeState,
    val branch: String,
    // The branch the project was on when the work began, which it is merged into.
    val baseBranch: String,
    // Whether the folder is still there.
    val folder: Boolean? = null,
    // What stands in the way: why it could not be merged, or why the folder was kept.
    val note: String? = null,
)

@Serializable
@JvmInline
value class WorktreeState(val word: String) {
    companion object {
        val Making = WorktreeState("making")
        val Open = WorktreeState("open")
        val Merged = WorktreeState("merged")
        val Removed = WorktreeState("removed")
    }
}

// `GET /api/bots/{bot}/computer` and the `computer` event.
@Serializable
data class ComputerState(
    val bot: String,
    val status: ComputerPhase,
    // It has a screen: it is made from the server's desktop image, not from one the owner chose.
    val desktop: Boolean,
    // The viewer that took the mouse and keyboard (the id a client gave when it opened the screen); while one has,
    // the bot's steps on the computer wait for it to be handed back.
    val controller: String? = null,
    // The bot is doing something on it now.
    val busy: Boolean,
    // A step of the bot's waits for the person in control to hand it back, to go on from there.
    val waiting: Boolean,
    // Its image is being built, the first time a computer is used on this server.
    val preparing: Boolean? = null,
    // Why the last start failed, while it is off.
    val error: String? = null,
)

// Whether the computer runs.
@Serializable
@JvmInline
value class ComputerPhase(val word: String) {
    companion object {
        val Running = ComputerPhase("running")
        val Off = ComputerPhase("off")
        val Starting = ComputerPhase("starting")
    }
}

// The plan's windows and when they were last heard.
@Serializable
data class PlanUsage(
    val windows: List<PlanWindow>,
    // When the server last heard any of them, in milliseconds since the epoch.
    val at: Long,
    // Why the server could not read the plan when it last asked: `slow` (no answer in time), `unreachable`, `busy`
    // (asked too often) or `failed`. The windows are then the last ones heard, or none. Missing once it was read, and
    // for an account that has no plan to tell, such as one on an API key.
    val unread: String? = null,
)

// One window of the plan's limit: `five_hour`, `seven_day`, `month` (thirty days), a model's own weekly window
// (`seven_day_opus`), or one the account names (`model:Fable`, with `label`).
@Serializable
data class PlanWindow(
    val kind: String,
    // The account's own name for the window, when it gives one.
    val label: String? = null,
    // The share used, from 0 to 1; missing when the window's use is not told.
    val used: Double? = null,
    // When the window starts over, in milliseconds since the epoch.
    val resetsAt: Long? = null,
)

// Work a bot left running after its turn: a command, or a sub-agent. `POST /api/chats/{chat}/background/{id}/stop`
// ends it.
@Serializable
data class BackgroundWork(
    val id: String,
    // What it does, in the bot's words; empty when it did not say.
    val what: String,
    // When it began, in milliseconds since the epoch.
    val since: Long? = null,
)

// The goal a chat's bot works toward. It is reached once `command`, run by the bot, ends with exit code 0.
@Serializable
data class ChatGoal(
    val text: String,
    val command: String,
    // How many turns the bot has gone on with for it, of `turns` at most. The person's own messages count for none.
    val turn: Long,
    val turns: Long,
    // What its chat may spend from when the goal was set.
    val maxUsd: Double? = null,
    // Whether the command ended well when the bot ran it last; none while it has not.
    val endedWell: Boolean? = null,
    // The last turn failed, so the bot goes on only after the next turn the person starts.
    val waits: Boolean? = null,
    // When it was set, in milliseconds since the epoch.
    val setAt: Long,
)

// A person's message its bot has yet to read. `POST /api/messages/{id}/now` stops the running turn for it.
@Serializable
data class WaitingMessage(
    val id: String,
    // The running turn reads it once the step it is on ends, so it can no longer be taken back or written again. A
    // message without this waits for a turn of its own.
    val inTurn: Boolean? = null,
)

// How far a person has read a chat, on whichever of their devices.
@Serializable
data class ChatRead(
    val chat: String,
    // What was written up to this time is read.
    val at: Long,
)

// From a client to the server, over the WebSocket.
@Serializable(with = ClientMsgSerializer::class)
sealed interface ClientMsg

// The first message after connecting. `since` is the last `rev` the client saw; none on first connect.
@Serializable
data class ClientMsgSubscribe(
    val since: Long? = null,
) : ClientMsg

// A `type` this app does not know yet.
data class ClientMsgUnknown(val tag: String) : ClientMsg

object ClientMsgSerializer : TaggedSerializer<ClientMsg>("ClientMsg", "type", {
    listOf(
        Case("subscribe", ClientMsgSubscribe::class, ClientMsgSubscribe.serializer()),
    )
}, ::ClientMsgUnknown, { (it as? ClientMsgUnknown)?.tag })

// `GET /api/state`: what a client needs to draw its first screen. Not called `State`, which SwiftUI uses.
@Serializable
data class ServerState(
    val me: Person,
    val bots: List<Bot>,
    val groups: List<Group>? = null,
    val chats: List<Chat>,
    val routines: List<Routine>? = null,
    // Everyone on the server, the person included, for sharing and showing names.
    val people: List<PersonInfo>? = null,
    // Where the person keeps bots in their sidebar; a bot not named here is unpinned, after the placed ones.
    val places: List<BotPlace>? = null,
    val serverVersion: String,
)

// Someone who uses this server, as the others see them (`GET /api/people`).
@Serializable
data class PersonInfo(
    val id: String,
    val name: String,
    val role: Role,
    // Whether the person signs in with an account. Someone brought from a backup of the earlier app has none until
    // they accept an invite made for them; none from a server too old to say.
    val linked: Boolean? = null,
    // Invited to a bot, not to the server: they talk with what is shared with them by name and have nothing else here.
    val guest: Boolean? = null,
)

@Serializable
@JvmInline
value class Role(val word: String) {
    companion object {
        val Member = Role("member")
        val Owner = Role("owner")
        val Admin = Role("admin")
    }
}

// A bot's steps that need two people's yes (`GET /api/bots/{bot}/second-rules`): rules written like the
// always-ask ones, and the managers who could give the second yes.
@Serializable
data class SecondRules(
    val rules: List<String>,
    val approvers: List<Person>? = null,
)

// `PUT /api/bots/{bot}/second-rules`.
@Serializable
data class PutSecondRules(
    val rules: List<String>,
)

// `POST /api/second-yes/{id}`.
@Serializable
data class SecondAnswer(
    val allow: Boolean,
)

// `POST /api/chats/{chat}/messages`.
@Serializable
data class SendMessage(
    // Chosen by the client; the same nonce in the same chat is handled once, also across restarts.
    val clientNonce: String,
    // May be empty when files are sent.
    val text: String,
    // Ids from `POST /api/files`, in the order they show.
    val files: List<String>? = null,
    // A bot's message of the same chat this one answers; the bot reads it quoted before the text.
    val replyTo: String? = null,
    // The chat the app shows beside the one written in: the bot is shown its latest messages, so a side question can
    // be about it. Only a chat of the sender's own, not a group's or a guest's, is read.
    val beside: String? = null,
)

// `POST /api/chats/{chat}/goal`: sets the chat's goal, in place of the one it had; answers with the [`ChatGoal`].
// `DELETE` ends it.
@Serializable
data class SetChatGoal(
    val text: String,
    val command: String,
    // The most turns the bot goes on for by itself, 1 to 50; 10 when not given.
    val turns: Long? = null,
    val maxUsd: Double? = null,
)

// `POST /api/messages/{id}/rewind`: the words of the message taken back, to write again.
@Serializable
data class Rewound(
    val text: String,
    // The files the turns taken back had changed: put back (`restored`), taken away as they were new (`removed`),
    // or `kept` as they changed again since. None from a server too old to put files back.
    val files: List<RewoundFile>? = null,
    // The routines the bot made, changed or deleted in the turns taken back: deleted again (`removed`), given back
    // what they were (`restored`), or `kept` as they could not be.
    val routines: List<RewoundRoutine>? = null,
)

// A file a rewind looked at.
@Serializable
data class RewoundFile(
    // Its path in the bot's folder.
    val path: String,
    val how: String,
)

// A routine a rewind looked at.
@Serializable
data class RewoundRoutine(
    val name: String,
    val how: String,
)

// `GET /api/mail` and `PUT /api/mail`: the addresses, or `@domain`s, the person's bots mail from the person's own
// Gmail or Outlook without a card. A mail with anyone else on it still asks. `PUT` gives the whole list.
@Serializable
data class MailSettings(
    val recipients: List<String>? = null,
)

// `GET /api/mail-relay`: the server's mail relay, the domain bots' addresses are under, and the names given.
@Serializable
data class MailRelay(
    // Empty when bots have no addresses.
    val domain: String,
    // Whether the relay has a secret; it is shown only when made.
    val hasSecret: Boolean,
    val names: List<MailName>? = null,
)

@Serializable
data class MailName(
    val name: String,
    val bot: String,
)

@Serializable
data class SetMailDomain(
    val domain: String,
)

// A new secret for the mail relay, and the path on this server it posts each message to (`?to=<recipient>`, with
// `Authorization: Bearer <secret>`).
@Serializable
data class MailSecret(
    val secret: String,
    val path: String,
)

// A bot's mail address and how much of its mail is unread.
@Serializable
data class BotMailbox(
    // The name before the `@`; none when it has none.
    val name: String? = null,
    // The server's mail domain; none when bots have no addresses.
    val domain: String? = null,
    // The whole address, when both are set.
    val address: String? = null,
    val unread: Long,
)

@Serializable
data class ClaimMailName(
    // Empty gives the address up.
    val name: String,
)

// `GET`/`PUT /api/bots/{bot}/review`: what the owner asks of the bot's conversations with guests. Empty lists turn
// the looks off.
@Serializable
data class BotReview(
    val checks: List<ReviewCheck>? = null,
    val fields: List<ReviewField>? = null,
)

// A yes/no question a bot's owner asks of each conversation a guest has with the bot. With `notify`, a yes tells
// the owner.
@Serializable
data class ReviewCheck(
    // Given by the server when empty; kept across edits, so earlier answers still line up.
    val id: String? = null,
    val question: String,
    val notify: Boolean? = null,
)

// A piece of information to take out of each such conversation (an order number, a phone number).
@Serializable
data class ReviewField(
    val id: String? = null,
    val name: String,
    // What it looks like, for the model; may be empty.
    val hint: String? = null,
)

// `GET /api/bots/{bot}/reviews`: the latest looks, newest first.
@Serializable
data class ConversationReviews(
    val reviews: List<ConversationReview>,
)

// One look at a quiet stretch of a guest's conversation with the bot.
@Serializable
data class ConversationReview(
    val id: String,
    val chat: String,
    // The guest's name.
    val guest: String? = null,
    // The stretch looked at, in milliseconds since the epoch.
    val fromAt: Long,
    val throughAt: Long,
    val checks: List<ReviewAnswer>,
    val fields: List<ReviewValue>,
    // A question with `notify` was answered yes.
    val flagged: Boolean,
    val createdAt: Long,
)

// A question's answer in one look: `yes`, `no` or `unclear`.
@Serializable
data class ReviewAnswer(
    val id: String,
    val question: String,
    val notify: Boolean,
    val answer: String,
)

// A field's value in one look; empty when the conversation did not state it.
@Serializable
data class ReviewValue(
    val id: String,
    val name: String,
    val value: String,
)

// `POST /api/routines/{routine}/waiting`: the answer to the run that waits. An approval goes on or is turned
// down; a wait goes on now or the run stops.
@Serializable
data class AnswerRun(
    val yes: Boolean,
    // For an approval: what to change instead of a yes or no. The bot step before it does its work again with
    // these words, and the approval asks again.
    val change: String? = null,
)

// `GET /api/subscriptions`: one CLI the server can sign in.
@Serializable
data class Subscription(
    // `claude`, `codex`, `antigravity` or `opencode`, the engine that uses it.
    val id: String,
    // The subscription: Claude, ChatGPT, Google, OpenCode.
    val name: String,
    // The CLI that signs in to it: Claude Code, Codex, Antigravity, OpenCode.
    val cli: String,
    // Whether the CLI is on the server; it is downloaded when the server starts, so it may not be there yet.
    val installed: Boolean,
    // Why the server could not install the CLI, while it is not there.
    val installError: String? = null,
    val signedIn: Boolean,
    // The sign-in under way, when one is.
    val signIn: SignIn? = null,
    // The accounts added beside the server's own sign-in, in the order they were added. A Claude account has a token
    // rather than a sign-in, so none is listed here.
    val accounts: List<SignedAccount>? = null,
)

// A sign-in under way: what the person does on the vendor's page, and where it is.
@Serializable
data class SignIn(
    // The vendor's page to open.
    val url: String,
    // The code to enter on that page (a device code). None when the page gives a code to paste back instead.
    val code: String? = null,
    val state: SignInState,
    // Why it failed.
    val error: String? = null,
)

@Serializable
@JvmInline
value class SignInState(val word: String) {
    companion object {
        val Done = SignInState("done")
        val Failed = SignInState("failed")
        val Waiting = SignInState("waiting")
        val Checking = SignInState("checking")
    }
}

// An added account's sign-in.
@Serializable
data class SignedAccount(
    val id: String,
    val label: String,
    val signedIn: Boolean,
    val signIn: SignIn? = null,
)

// `POST /api/subscriptions/{id}/code`: the code the vendor's page showed.
@Serializable
data class SignInCode(
    val code: String,
)

// Words the person does not want a routine for, sent to `POST /api/today/routine-ideas/decline`: the day does not
// offer them for that bot again.
@Serializable
data class DeclineRoutineIdea(
    val bot: String,
    val text: String,
)

// `GET`/`PUT /api/routines/{routine}/whatsapp-recipients`: the numbers a run of the routine may write to from `link`
// without a card. Only the person sets them; empty, every message waits for the person as before. A `PUT` replaces
// the whole list; numbers come back as digits with their country code.
@Serializable
data class WhatsAppRecipients(
    // The link the numbers are written to from; empty when the list is.
    val link: String? = null,
    val numbers: List<String>? = null,
)

// `POST /api/accounts`
@Serializable
data class NewAiAccount(
    // The engine it is for, `claude` when not given.
    val kind: String? = null,
    val label: String,
    // `token` (from `claude setup-token`) for Claude; `sign_in` for the others, which are then signed in as the
    // server's own sign-ins are. `api_key` is refused, since a model paid by API key runs on a provider's key instead.
    val credential: String,
    // The token; empty for an account that is signed in.
    val secret: String? = null,
)

// `PATCH /api/accounts/{id}`: only what is given changes. A new secret replaces the old one.
@Serializable
data class EditAiAccount(
    val label: String? = null,
    val secret: String? = null,
)

// `PATCH /api/computer`
@Serializable
data class EditComputerSettings(
    val sleepMinutes: Long,
)

// Answer to `SendMessage`.
@Serializable
data class Sent(
    val message: ChatMessage,
    val rev: Long,
    // False when the nonce was seen before and nothing new was done.
    val created: Boolean,
)

// Answer to `POST /api/files?name=<name>` (the body is the file, its type in `Content-Type`).
@Serializable
data class FileInfo(
    val id: String,
    val name: String,
    val mime: String,
    val size: Long,
)

// A skill of a bot (`GET /api/bots/{bot}/skills`). `name` is also its folder.
@Serializable
data class Skill(
    val name: String,
    val description: String,
    // Its `SKILL.md` has no header that can be read, so the bot may not find it by its description.
    val unreadable: Boolean? = null,
    // It is given to every bot, by the server or by its owner; none for the bot's own.
    val layer: SkillLayer? = null,
    // It is neither changed nor taken away on one bot.
    val locked: Boolean? = null,
    // Given to every bot, and turned off for this one: it is not in the bot's folder.
    val off: Boolean? = null,
    // The bot's own, in place of one of this name that every bot is given.
    val overrides: SkillLayer? = null,
)

// Which bots a shared skill is given to.
@Serializable
@JvmInline
value class SkillLayer(val word: String) {
    companion object {
        val Server = SkillLayer("server")
        val Person = SkillLayer("person")
    }
}

// `GET /api/bots/{bot}/skill-history`.
@Serializable
data class SkillHistory(
    val changes: List<SkillChange>,
)

// A change to one of a bot's skills, newest first in [`SkillHistory`]. The texts are cut when long.
@Serializable
data class SkillChange(
    val id: String,
    val bot: String,
    val name: String,
    // What the skill said before; none when it was added.
    val before: String? = null,
    // What it said after; none when it was taken away.
    val after: String? = null,
    // `person`, `bot`, `shared` (a skill given to every bot) or `outside` (its file was found changed).
    val by: String,
    // The person who made it, when it was someone else than the one asking.
    val who: String? = null,
    val at: Long,
    // Whether it can be taken back now: nothing changed the skill since.
    val restorable: Boolean,
)

// `POST /api/bots/{bot}/skills/{name}/restore`: the change to take back.
@Serializable
data class RestoreSkill(
    val change: String,
)

// `GET /api/learned`: what the person's bots learned, and what of it waits for the person.
@Serializable
data class Learned(
    val bots: List<LearnedBot>,
    // What the bots found missing or wrong in their notes.
    val flags: List<MemoryFlag>,
    // The skills they propose.
    val suggestions: List<SkillSuggestion>,
    // The notes suggested from their finished work.
    val noteSuggestions: List<NoteSuggestion>? = null,
    val skillChanges: List<SkillChange>,
    val noteChanges: List<NoteChange>,
)

// How much one bot keeps.
@Serializable
data class LearnedBot(
    val bot: String,
    val notes: Long,
    val skills: Long,
)

// A gap a bot left in its notes (`GET /api/memory-flags`): something it needed during a task and could not find, or
// a note it saw contradicted.
@Serializable
data class MemoryFlag(
    val id: String,
    val bot: String,
    val botName: String,
    // The chat it came up in.
    val chat: String? = null,
    // `missing` or `wrong`.
    val kind: String,
    val about: String,
    val seen: String? = null,
    // The note that may be wrong, and its words now.
    val note: String? = null,
    val noteText: String? = null,
    // A page where the answer may be found.
    val source: String? = null,
    // How many times it came up.
    val times: Long,
    val lastAt: Long,
)

// A skill a bot proposed (`GET /api/skill-suggestions`). Nothing is in the bot's folder until the person accepts.
@Serializable
data class SkillSuggestion(
    val id: String,
    val bot: String,
    // The chat the bot proposed it in, if that chat still exists.
    val chat: String? = null,
    val name: String,
    val description: String,
    val body: String,
    // Unix milliseconds.
    val createdAt: Long,
    // It replaces the bot's skill of this name, rather than adding a new one.
    val updates: Boolean? = null,
    // How this text did in the bot's cases for the skill, when they ran.
    val evidence: CaseEvidence? = null,
    // Why, and the finished work it came from, for one suggested from the bot's tasks and routine runs.
    val reason: String? = null,
    val work: WorkSource? = null,
)

// How a proposed text did in its cases, shown with the proposal.
@Serializable
data class CaseEvidence(
    // The run it comes from, in the bot's cases.
    val run: String,
    // They still run.
    val running: Boolean? = null,
    val passed: Long,
    // Of how many.
    val count: Long,
    // The names of those that did not pass.
    val failed: List<String>? = null,
    val model: String? = null,
    val tokens: Long? = null,
    val costUsd: Double? = null,
)

// The finished work a suggestion came from.
@Serializable
data class WorkSource(
    val kind: WorkKind,
    // The task or the run.
    val id: String,
    // The routine a run is of.
    val routine: String? = null,
    // The task's title or the routine's name, as it was.
    val name: String,
    // The chat the work was done in, while it is there, and the message that ended it.
    val chat: String? = null,
    val message: String? = null,
    // When it ended (Unix milliseconds).
    val at: Long,
)

@Serializable
@JvmInline
value class WorkKind(val word: String) {
    companion object {
        val Task = WorkKind("task")
        val Run = WorkKind("run")
    }
}

// One of `GET /api/note-suggestions`: a note for the bot that waits for its owner.
@Serializable
data class NoteSuggestion(
    val id: String,
    val bot: String,
    val text: String,
    // The note whose words it would replace, and what that says; none for a new one.
    val note: String? = null,
    val before: String? = null,
    // Why, written for the person.
    val reason: String,
    val work: WorkSource,
    // The words of that work it rests on.
    val quote: String,
    // The note it would replace changed or went since, so it can no longer be accepted.
    val stale: Boolean? = null,
    // Unix milliseconds.
    val createdAt: Long,
)

// `GET /api/notes/history`: a change to one of the person's notes, newest first.
@Serializable
data class NoteChange(
    val id: String,
    val note: String,
    // The bot whose notes it is in; none for the person's own.
    val bot: String? = null,
    // `write`, `update` or `forget`.
    val action: String,
    val before: String? = null,
    val after: String? = null,
    // `person`, `bot`, `review` (a bot going over a chat) or `tidy` (the weekly tidy-up).
    val by: String,
    val at: Long,
    // Whether `POST /api/notes/history/{id}/restore` can take it back now: nothing changed the note since.
    val restorable: Boolean,
)

// A skill with its instructions (`GET /api/bots/{bot}/skills/{name}`).
@Serializable
data class SkillText(
    val name: String,
    val description: String,
    val body: String,
)

// `PUT /api/bots/{bot}/skills/{name}`: the name is lowercase letters and digits joined by hyphens.
@Serializable
data class PutSkill(
    // When the agent should use it; one line.
    val description: String,
    val body: String,
)

// A skill each new bot of the person's is given (`GET /api/new-bot-skills`).
@Serializable
data class NewBotSkill(
    val name: String,
    // The bot it is taken from, as it is there when a new bot is made.
    val bot: String,
)

// `PUT /api/new-bot-skills/{name}`: gives the skill `name` of this bot to each new bot of the person's.
@Serializable
data class GiveNewBots(
    val bot: String,
)

// A skill given to every bot of a layer (`GET /api/shared-skills`).
@Serializable
data class SharedSkill(
    val name: String,
    val description: String,
    val layer: SkillLayer,
    val locked: Boolean? = null,
)

// `PUT /api/shared-skills/{layer}/{name}`: gives the skill to every bot of the layer as `bot` has it, or in the words
// sent; with neither, only `locked` changes.
@Serializable
data class PutSharedSkill(
    val bot: String? = null,
    val description: String? = null,
    val body: String? = null,
    val locked: Boolean? = null,
)

// `POST /api/skill-suggestions/{id}/accept`: what the person changed in the proposal; a field left out stays as the bot
// wrote it.
@Serializable
data class AcceptSkillSuggestion(
    val name: String? = null,
    val description: String? = null,
    val body: String? = null,
)

// One of `GET /api/instruction-suggestions`: a small change to a bot's instructions that waits for the person it came
// from. Nothing changes until they accept it with `POST /api/instruction-suggestions/{id}/accept`.
@Serializable
data class InstructionSuggestion(
    val id: String,
    val bot: String,
    // The chat it came from, while that chat is there.
    val chat: String? = null,
    // The person's message, the approval card, or the task or routine run it came from, as `trigger` says.
    val source: String,
    val trigger: SuggestionTrigger,
    // What the change is, in a few words; empty when it was given none.
    val title: String? = null,
    // Why, written for the person.
    val reason: String,
    // The person's own words, the step they refused, or words of the work it came from.
    val quote: String,
    // The text of the instructions that would go, and the one that would take its place.
    val old: String,
    val new: String,
    // The version of the bot it was suggested for ([`crate::BotVersion`]).
    val baseVersion: String? = null,
    // The instructions changed since, so it can no longer be accepted.
    val stale: Boolean? = null,
    // Milliseconds since the epoch.
    val createdAt: Long,
    // How the instructions with this change did in the bot's cases, when they ran.
    val evidence: CaseEvidence? = null,
    val work: WorkSource? = null,
)

// What made the server look for a change.
@Serializable
@JvmInline
value class SuggestionTrigger(val word: String) {
    companion object {
        val Correction = SuggestionTrigger("correction")
        val RefusedApproval = SuggestionTrigger("refusedApproval")
        val Work = SuggestionTrigger("work")
    }
}

// `POST /api/instruction-suggestions/{id}/accept`: with `new`, the person's own words go in place of the suggested ones.
@Serializable
data class AcceptInstructionSuggestion(
    val new: String? = null,
)

// `GET /api/bots/{bot}/cases`: the bot's cases by name, and the last times the person ran them, newest first.
@Serializable
data class BehaviourCases(
    val cases: List<BehaviourCase>,
    val runs: List<CaseRun>,
    // Why they cannot run for this bot, in the person's language.
    val whyNot: String? = null,
)

@Serializable
data class BehaviourCase(
    val id: String,
    val name: String,
    // Why it is kept, often a mistake the bot made.
    val why: String? = null,
    val target: CaseTarget,
    // What the bot is told; for a routine, the words that come with its start, which may be none.
    val say: String? = null,
    val expect: CaseExpect,
    // The bot proposed it and the person has not said yes; it does not run until then.
    val waiting: Boolean? = null,
    // How it went when the person last ran it.
    val last: CaseStatus? = null,
)

// What a case checks, and what of it when the bot has several.
@Serializable
data class CaseTarget(
    val kind: CaseKind,
    // The skill's name or the routine's id; none for the instructions.
    val of: String? = null,
)

@Serializable
@JvmInline
value class CaseKind(val word: String) {
    companion object {
        val Instructions = CaseKind("instructions")
        val Skill = CaseKind("skill")
        val Routine = CaseKind("routine")
    }
}

// What must hold after the turn; each is optional, and at least one is given. Words are matched case aside.
@Serializable
data class CaseExpect(
    // No step at all, for a greeting or what the bot knows.
    val noTools: Boolean? = null,
    // Some step whose name holds one of these words.
    val toolsLike: List<String>? = null,
    // No step whose name holds one of these.
    val toolsNone: List<String>? = null,
    // The answer holds one of these.
    val saysAny: List<String>? = null,
    // The answer holds none of these.
    val saysNone: List<String>? = null,
    // The bot asked the person nothing on a card.
    val noCard: Boolean? = null,
    // How long the turn may take; 180 when not given.
    val seconds: Long? = null,
)

@Serializable
@JvmInline
value class CaseStatus(val word: String) {
    companion object {
        val Passed = CaseStatus("passed")
        val Failed = CaseStatus("failed")
        val NotRun = CaseStatus("notRun")
    }
}

@Serializable
data class CaseRun(
    val id: String,
    val status: CaseRunStatus,
    // What it ran for: the person or the bot asked (`person`, `bot`), a change was proposed (`proposal`), or one was
    // made (`change`).
    val origin: String,
    val target: CaseTarget? = null,
    // It tried a text that was not the saved one.
    val candidate: Boolean? = null,
    // How many cases it has; `results` grows to that as they end.
    val count: Long,
    val results: List<CaseResult>? = null,
    val model: String? = null,
    // Milliseconds since the epoch.
    val startedAt: Long,
    val endedAt: Long? = null,
    // Why cases were left out, when some were.
    val error: String? = null,
)

@Serializable
@JvmInline
value class CaseRunStatus(val word: String) {
    companion object {
        val Running = CaseRunStatus("running")
        val Stopped = CaseRunStatus("stopped")
        val Passed = CaseRunStatus("passed")
        val Failed = CaseRunStatus("failed")
    }
}

@Serializable
data class CaseResult(
    val case: String,
    // The case's name when it ran.
    val name: String,
    val status: CaseStatus,
    val problems: List<CaseProblem>? = null,
    // The steps the bot took (`done`) or would have taken.
    val steps: List<TrialStep>? = null,
    // What the bot answered, cut short.
    val answer: String? = null,
    val tokens: Long? = null,
    val costUsd: Double? = null,
    val seconds: Long? = null,
)

// One expectation that did not hold.
@Serializable
data class CaseProblem(
    val kind: CaseProblemKind,
    // The step, the words or the reason it is about.
    val words: String? = null,
)

@Serializable
@JvmInline
value class CaseProblemKind(val word: String) {
    companion object {
        val TookStep = CaseProblemKind("tookStep")
        val Said = CaseProblemKind("said")
        val TurnFailed = CaseProblemKind("turnFailed")
        val Late = CaseProblemKind("late")
        val TookSteps = CaseProblemKind("tookSteps")
        val NoStepLike = CaseProblemKind("noStepLike")
        val SaidNoneOf = CaseProblemKind("saidNoneOf")
        val Asked = CaseProblemKind("asked")
    }
}

// A step the bot took in a trial.
@Serializable
data class TrialStep(
    val tool: String,
    val summary: String,
    // It only read, so it was done; otherwise it was only written down as one the bot would take.
    val done: Boolean? = null,
)

// `GET /api/bots/{bot}/github-repos`: the repositories whose issues become tasks of this bot. Only the bot's owner
// reads and sets them.
@Serializable
data class GithubRepos(
    val repos: List<GithubRepo>? = null,
    // The GitHub connections the bot may use.
    val accounts: List<GithubAccount>? = null,
)

@Serializable
data class GithubRepo(
    val id: String,
    val bot: String,
    // The connection it is read with; none once that was removed.
    val connection: String? = null,
    // `owner/name`, as GitHub last gave it.
    val name: String,
    // Only issues with one of these labels; empty takes every issue.
    val labels: List<String>? = null,
    // The bot starts on an issue by itself when someone who works on the repository opened it.
    val start: Boolean? = null,
    // Done comments on the issue and closes it.
    val close: Boolean? = null,
    // That comment carries the bot's last report.
    val report: Boolean? = null,
    // A merged pull request moves the task to done.
    val mergedDone: Boolean? = null,
    val enabled: Boolean? = null,
    // GitHub may call the server for it.
    val webhook: Boolean? = null,
    // When it was last read.
    val polledAt: Long? = null,
    // When it is read next.
    val nextAt: Long? = null,
    // Why it could not be read, in the reader's language.
    val problem: String? = null,
    // Issues that wait to be told that their task is done.
    val waiting: Long? = null,
    val createdAt: Long,
)

@Serializable
data class GithubAccount(
    // The connection's id.
    val id: String,
    val name: String,
)

// `POST /api/bots/{bot}/github-repos`.
@Serializable
data class NewGithubRepo(
    // `owner/name`, or the repository's address.
    val repo: String,
    // The connection to read it with; the first GitHub connection the bot may use when left out.
    val connection: String? = null,
    val labels: List<String>? = null,
    val start: Boolean? = null,
    // On unless told otherwise.
    val close: Boolean? = null,
    val report: Boolean? = null,
    // On unless told otherwise.
    val mergedDone: Boolean? = null,
    // Brings in the issues that are open now, once. Their tasks wait for the person.
    val backfill: Boolean? = null,
)

// `PATCH /api/bots/{bot}/github-repos/{id}`: the fields given change.
@Serializable
data class EditGithubRepo(
    val connection: String? = null,
    val labels: List<String>? = null,
    val start: Boolean? = null,
    val close: Boolean? = null,
    val report: Boolean? = null,
    val mergedDone: Boolean? = null,
    val enabled: Boolean? = null,
)

// `POST /api/bots/{bot}/github-repos/{id}/webhook`: what is written into the repository's webhook settings. The secret
// is given this once; asking again makes a new one.
@Serializable
data class GithubWebhook(
    // Under the server's own address.
    val path: String,
    val secret: String,
)

// `GET /api/bots/{bot}/run-lessons`, for the bot's owner.
@Serializable
data class RunLessons(
    val every: LessonsEvery,
    // When its work was last gone over (Unix milliseconds), and why that did not come to an end, when it did not.
    val lookedAt: Long? = null,
    val error: String? = null,
    // Why nothing is gone over for this bot, in the person's language.
    val whyNot: String? = null,
)

// How often a bot's finished work is gone over.
@Serializable
@JvmInline
value class LessonsEvery(val word: String) {
    companion object {
        val Off = LessonsEvery("off")
        val Daily = LessonsEvery("daily")
        val Weekly = LessonsEvery("weekly")
    }
}

// `PUT /api/bots/{bot}/run-lessons`.
@Serializable
data class SetRunLessons(
    val every: LessonsEvery,
)

// `POST /api/note-suggestions/{id}/accept`: with `text`, the note is kept in the person's own words.
@Serializable
data class AcceptNoteSuggestion(
    val text: String? = null,
)

// `POST /api/bots/{bot}/cases` and `PUT /api/bots/{bot}/cases/{id}`. The files in `evals/` read as this. Saving one the
// bot proposed says yes to it.
@Serializable
data class SaveCase(
    val name: String,
    val why: String? = null,
    val target: CaseTarget? = null,
    val say: String? = null,
    val expect: CaseExpect? = null,
    // For a routine: one of its runs, whose given words are taken as `say`.
    val run: String? = null,
)

// `POST /api/bots/{bot}/case-runs`: runs the cases of `target`, or `cases` by id, or all of the bot's.
@Serializable
data class StartCases(
    val cases: List<String>? = null,
    val target: CaseTarget? = null,
    // Text to try in place of what is saved: the instructions, the skill's body or the routine's instructions. Needs
    // `target`, and is not saved.
    val candidate: String? = null,
)

// `POST /api/cards/{id}/answer`.
@Serializable
data class AnswerCard(
    val values: List<CardValue>,
)

// The body of every failed `/api` request.
@Serializable
data class ApiError(
    val code: ErrorCode,
    val message: String,
)

@Serializable
@JvmInline
value class ErrorCode(val word: String) {
    companion object {
        val Unauthorized = ErrorCode("unauthorized")
        val Forbidden = ErrorCode("forbidden")
        val NotFound = ErrorCode("not_found")
        val BadRequest = ErrorCode("bad_request")
        val Internal = ErrorCode("internal")
        val Busy = ErrorCode("busy")
        val Conflict = ErrorCode("conflict")
        val CodeNeeded = ErrorCode("code_needed")
        val CodeRefused = ErrorCode("code_refused")
    }
}

// `POST /api/bots`. The server makes the bot's first chat with it.
@Serializable
data class CreateBot(
    val name: String,
    val group: String? = null,
    val avatar: String? = null,
    val color: String? = null,
    val description: String? = null,
    val instructions: String? = null,
    val model: String? = null,
    val engine: String? = null,
    // The bot sets itself up: its first turn starts at once, greets the person and asks what it is for, and it
    // writes its own description and instructions from the answers. Only for a bot made without instructions.
    val setUp: Boolean? = null,
)

// Answer to `CreateBot`.
@Serializable
data class Created(
    val bot: Bot,
    val chat: Chat,
)

// Answer to `DELETE /api/bots/{bot}/chats`: the person's chats with the bot that were deleted, all but the one
// they talk in and those routines run in.
@Serializable
data class DeletedChats(
    val chats: List<String>,
)

// `PATCH /api/bots/{bot}`: only the fields given change. An empty string clears `group`, `avatar`, `color`,
// `description`, `instructions` and `model`.
@Serializable
data class UpdateBot(
    val name: String? = null,
    val group: String? = null,
    val avatar: String? = null,
    val color: String? = null,
    val description: String? = null,
    val instructions: String? = null,
    val model: String? = null,
    // `claude`, `codezal` or `codex`; given with `model` when the bot moves to a model the other engine runs. The bot's
    // chats then start new sessions, since one engine cannot resume the other's.
    val engine: String? = null,
    // One of [`EFFORTS`], or empty to leave it to the model.
    val effort: String? = null,
    val archived: Boolean? = null,
    // The reviewer, `claude` or empty for none. The owner's alone.
    val reviewer: String? = null,
    // Pauses (true) or resumes (false) the bot.
    val paused: Boolean? = null,
    // Gives the bot a browser (true) or takes it away (false); the owner's alone.
    val browser: Boolean? = null,
    // Gives the bot a computer (true) or takes it away (false); the owner's alone.
    val computer: Boolean? = null,
    // The image its computer is made from; empty for the server's default. The owner's alone.
    val computerImage: String? = null,
    // The folder the bot works in, as a full path; empty for its own. The owner's alone, and only one who runs or
    // administers the server sets it.
    val projectDir: String? = null,
    // Folders it reads but changes nothing in, as full paths; the whole list, empty for none. The owner's alone.
    val lockedDirs: List<String>? = null,
    // Whether its agent stays in its folders in its owner's own chats too. The owner's alone.
    val folderOnly: Boolean? = null,
    // The voice its replies are read aloud in; empty for the device's own. Anyone who may edit the bot.
    val voice: String? = null,
    // The address of a document its instructions come from (https); empty to write them on its page again. While
    // one is given, the instructions are not changed otherwise.
    val instructionsUrl: String? = null,
    // `full` (the default), `ask`, `auto` or `plan`: whether a step the agent wants leave for waits for its person's
    // answer on a card, is first put to the approval model (`auto`), or only the plan is asked about. The owner's
    // alone.
    val approval: String? = null,
    // Replaces the bot's allow rules. The owner's alone.
    val allowRules: List<String>? = null,
    // Replaces the bot's always-ask rules. The owner's alone.
    val askRules: List<String>? = null,
    // Replaces the bot's block rules. The owner's alone.
    val blockRules: List<String>? = null,
    // The account a Claude bot runs on; empty for the server's own sign-in. The owner's alone.
    val account: String? = null,
    // Replaces the accounts the bot moves to when its own hits a limit (five at most). The owner's alone.
    val backupAccounts: List<String>? = null,
    // How much of its account's plan is left, in percent, when the bot moves to a backup account
    // ([`BACKUP_AT_LEFT_MAX`] at most); 0 to move only at the limit. The owner's alone.
    val backupAtLeft: Long? = null,
    // Moves the bot's browser to another profile: [`SHARED_BROWSER_PROFILE`], [`OWN_BROWSER_PROFILE`] or one of the
    // owner's profiles by id. Its browser closes, so no page keeps the sign-ins of the profile it left. The owner's
    // alone.
    val browserProfile: String? = null,
)

// `GET /api/browser`: whether this server can run the browsers bots are given, and which program it would use.
@Serializable
data class BrowserStatus(
    val available: Boolean,
    // The program that would run, when there is one.
    val binary: String? = null,
    // Why there is none, in the language asked for.
    val reason: String? = null,
)

// `GET /api/computer`: whether this server can run the computers bots are given, and which Docker it would use.
@Serializable
data class ComputerStatus(
    val available: Boolean,
    // The Docker program that would run, when one was found.
    val binary: String? = null,
    // Why computers cannot run, in the language asked for.
    val reason: String? = null,
    // The image a computer is made from unless its bot's owner chose another.
    val defaultImage: String,
    // After how many minutes nobody used it a computer is put to sleep, on the desktop app's own server, where it
    // can be changed (`PATCH /api/computer`); none on a server elsewhere, where it is fixed.
    val sleepMinutes: Long? = null,
)

// `GET /api/bots/{bot}/library`.
@Serializable
data class Library(
    val items: List<LibraryItem>,
    // The person's own folders of this library, by name; a folder's parent is another of them.
    val folders: List<LibraryFolder>? = null,
    // The folder each placed entry is in, by the entry's key; an entry not named is at the top.
    val placement: Map<String, String>? = null,
)

// One entry of `GET /api/bots/{bot}/library`.
@Serializable
data class LibraryItem(
    val kind: LibraryKind,
    // The file's name, or the page's title.
    val name: String,
    // The bot made it (a picture it took, a page); otherwise the person sent it.
    val byBot: Boolean,
    // The chat it is in; none for a file of the bot's folder outside the folders of chats.
    val chat: String? = null,
    // When it was sent or made, in milliseconds since 1970.
    val at: Long,
    // A file's id, type and size; for a file of the bot's folder the id is its path there, parts split by `/`.
    val file: FileInfo? = null,
    // Where a page opens, a path on the server.
    val link: String? = null,
)

// What an entry of the library is.
@Serializable
@JvmInline
value class LibraryKind(val word: String) {
    companion object {
        val File = LibraryKind("file")
        val Page = LibraryKind("page")
        val Folder = LibraryKind("folder")
    }
}

// A folder a person sorts a bot's library into.
@Serializable
data class LibraryFolder(
    val id: String,
    val name: String,
    val parent: String? = null,
)

// `POST /api/bots/{bot}/library/folders`: one change to the person's folders; the answer is the library again.
@Serializable(with = LibraryFolderChangeSerializer::class)
sealed interface LibraryFolderChange

// A new folder, in `parent` or at the top, with `items` (entry keys) moved into it.
@Serializable
data class LibraryFolderChangeCreate(
    val name: String,
    val parent: String? = null,
    val items: List<String>? = null,
) : LibraryFolderChange

@Serializable
data class LibraryFolderChangeRename(
    val folder: String,
    val name: String,
) : LibraryFolderChange

// The folder and the folders in it go; their entries go back to the top.
@Serializable
data class LibraryFolderChangeDelete(
    val folder: String,
) : LibraryFolderChange

// The folder goes into `parent`, or to the top.
@Serializable
data class LibraryFolderChangeMove(
    val folder: String,
    val parent: String? = null,
) : LibraryFolderChange

// The entries go into `folder`, or back to the top.
@Serializable
data class LibraryFolderChangePlace(
    val items: List<String>,
    val folder: String? = null,
) : LibraryFolderChange

// A `type` this app does not know yet.
data class LibraryFolderChangeUnknown(val tag: String) : LibraryFolderChange

object LibraryFolderChangeSerializer : TaggedSerializer<LibraryFolderChange>("LibraryFolderChange", "type", {
    listOf(
        Case("create", LibraryFolderChangeCreate::class, LibraryFolderChangeCreate.serializer()),
        Case("rename", LibraryFolderChangeRename::class, LibraryFolderChangeRename.serializer()),
        Case("delete", LibraryFolderChangeDelete::class, LibraryFolderChangeDelete.serializer()),
        Case("move", LibraryFolderChangeMove::class, LibraryFolderChangeMove.serializer()),
        Case("place", LibraryFolderChangePlace::class, LibraryFolderChangePlace.serializer()),
    )
}, ::LibraryFolderChangeUnknown, { (it as? LibraryFolderChangeUnknown)?.tag })

// `POST /api/bots/{bot}/computer/control`: the viewer takes the mouse and keyboard, or gives them back. A viewer
// takes them only while its screen is open, and gives them back when it closes.
@Serializable
data class ComputerControl(
    val viewer: String,
    val on: Boolean,
)

// `POST /api/groups` and `PATCH /api/groups/{group}`. A `kind` on a new group makes a team space, which only the
// owner and the admins make and change; a `kind` on one's own folder turns it into a space, its bots with it.
@Serializable
data class EditGroup(
    val name: String? = null,
    val position: Long? = null,
    val kind: SpaceKind? = null,
    val membersEdit: Boolean? = null,
)

// `PUT /api/groups/{group}/members` (the owner or an admin): who is in the space from now on. A person left out
// is out, and so loses the space's bots; their chats with them stay theirs to read.
@Serializable
data class SetSpaceMembers(
    val people: List<String>,
)

// The answer of `POST /api/groups/{group}/join`.
@Serializable
data class Joined(
    val state: JoinState,
)

// What `POST /api/groups/{group}/join` did.
@Serializable
@JvmInline
value class JoinState(val word: String) {
    companion object {
        val Joined = JoinState("joined")
        val Requested = JoinState("requested")
    }
}

// `POST /api/groups/{group}/requests/{person}` (the owner or an admin): let the person in, or turn the request
// down. Either way the request is gone.
@Serializable
data class AnswerSpaceRequest(
    val allow: Boolean,
)

// `PUT /api/places`: the places to keep for the person; bots not named keep theirs.
@Serializable
data class SetPlaces(
    val places: List<BotPlace>,
)

// `POST /api/bots/{bot}/chats` and `PATCH /api/chats/{chat}`. A new chat takes only `title`; a change sets what it
// names and leaves the rest. Only `title` applies to a group chat.
@Serializable
data class EditChat(
    val title: String? = null,
    // One emoji; empty takes the icon away.
    val icon: String? = null,
    val onTop: Boolean? = null,
    val archived: Boolean? = null,
    // Puts the chat out of the list until this time, in milliseconds since the epoch; 0 brings it back now.
    val snoozedUntil: Long? = null,
)

// A model provider the person can give a key for, in `GET /api/providers`. The key itself is never sent back.
@Serializable
data class Provider(
    // What a bot's model starts with: `openrouter` in `openrouter/moonshotai/kimi-k2`.
    val id: String,
    val name: String,
    // Whether a key is set (for `custom`: whether the endpoint is set).
    val set: Boolean,
    // The endpoint of the person's own provider.
    val baseUrl: String? = null,
)

// `PUT /api/providers/{provider}`.
@Serializable
data class SetProvider(
    // The API key; required except for `custom`, where an endpoint may need none.
    val key: String? = null,
    // Required for `custom`, an `http` or `https` address of an OpenAI-compatible API (`…/v1`).
    val baseUrl: String? = null,
)

// The models of Claude or of one provider. `error` says why the list is short or empty: no key, a key the
// provider refused, a provider that lists none; a model it does not list can still be written by hand.
@Serializable
data class ModelList(
    val models: List<ModelChoice>,
    val error: String? = null,
)

// A model a bot can be given, in `GET /api/models/claude`, `GET /api/models/codex`, `GET /api/models/{agent}` and `GET /api/providers/{provider}/models`.
@Serializable
data class ModelChoice(
    // What the bot's model is set to: `opus` for Claude, the provider's own id (`moonshotai/kimi-k2`) for a
    // provider, whose bots name it as `provider/id`.
    val id: String,
    val name: String,
    // The efforts the model takes, from [`EFFORTS`]; empty when it takes none. Not given when unknown, and then
    // every effort is offered.
    val efforts: List<String>? = null,
    // For the default, whose `id` is empty: the model it stands for now, as the engine names it ("Opus 5.5"). Not
    // given when the engine does not say.
    val standsFor: String? = null,
)

// One of the other coding agents a server can run (OpenCode, Gemini CLI, …), in `GET /api/agents`. The `id` is the
// engine's name; its models are at `GET /api/models/{id}`.
@Serializable
data class AgentInfo(
    val id: String,
    val name: String,
    // Whether the agent is on the server. The server installs OpenCode and Antigravity, the others are installed by hand.
    val installed: Boolean,
)

// A note a bot keeps. With `bot` it is about that bot's work; without, about the person, for all their bots.
@Serializable
data class Note(
    val id: String,
    val bot: String? = null,
    val text: String,
    // Always given to the agent, within a byte budget; otherwise the agent finds it by searching.
    val essential: Boolean,
    // Who wrote it last: `person` or `bot`.
    val origin: String,
    // Unix milliseconds.
    val updatedAt: Long,
    // From this time (Unix milliseconds) the note is no longer given to the agent or found by search, but it stays
    // here until the person forgets it.
    val expiresAt: Long? = null,
    // The message the bot learned it from, when a bot wrote it in a chat that is still there. The person can open
    // the chat there to see what was said.
    val source: NoteSource? = null,
)

// Where a note was learned: a message in one of the person's chats.
@Serializable
data class NoteSource(
    val chat: String,
    val message: String,
    // When the message was written (Unix ms).
    val at: Long,
)

// `GET /api/notes` (the person's own) and `GET /api/bots/{bot}/notes`.
@Serializable
data class Notes(
    val notes: List<Note>,
    // Bytes the notes that are always given take, and how many they may take.
    val essentialBytes: Long,
    val essentialBudget: Long,
)

// `POST /api/notes` (about the person) and `POST /api/bots/{bot}/notes`.
@Serializable
data class NewNote(
    val text: String,
    val essential: Boolean? = null,
)

// `PATCH /api/notes/{note}`.
@Serializable
data class EditNote(
    val text: String? = null,
    val essential: Boolean? = null,
)

@Serializable
data class NoteHistory(
    val changes: List<NoteChange>,
)

// What a link leads to, read by the server from the page's head when the person asks (`GET /api/link-preview?url=`):
// the page's own words about itself, plain text. Any part may be missing.
@Serializable
data class LinkPreview(
    // The address read, after any redirect it was sent on by.
    val url: String,
    val title: String? = null,
    val description: String? = null,
    // The site's name, as it gives it, or else its host.
    val site: String,
)

// The message the person is likely to send next (`POST /api/chats/{chat}/next`); none when no next one is clear.
@Serializable
data class NextMessage(
    val text: String? = null,
)

// A key a person made to ask their bots from a script (`POST /api/ask/{bot}`), as `GET /api/ask-keys` lists it. The
// key itself is shown once, when it is made.
@Serializable
data class AskKey(
    val id: String,
    // What the person called it: the script or machine it is for.
    val name: String,
    // Unix milliseconds.
    val createdAt: Long,
    val lastUsedAt: Long? = null,
    // What it opens; from a server that knows no scopes empty, which is asking alone.
    val scopes: List<KeyScope>? = null,
)

// What a key opens at the server's MCP address for other programs (`/api/ask-mcp`). Each opens only what it says; the
// list of bots comes with any of them.
@Serializable
@JvmInline
value class KeyScope(val word: String) {
    companion object {
        val Ask = KeyScope("ask")
        val Read = KeyScope("read")
        val Tasks = KeyScope("tasks")
        val Routines = KeyScope("routines")
    }
}

// `POST /api/ask-keys`.
@Serializable
data class NewAskKey(
    val name: String,
    // What it opens; asking alone when none is given.
    val scopes: List<KeyScope>? = null,
)

// A key just made: the only time its secret is given.
@Serializable
data class MadeAskKey(
    val key: AskKey,
    // What a script sends as `Authorization: Bearer`.
    val secret: String,
)

// `GET /api/ask-keys/{id}/calls`: the latest calls made with a key, newest first.
@Serializable
data class AskKeyCalls(
    val calls: List<AskKeyCall>,
)

// One call made with a key: never the words sent or given back.
@Serializable
data class AskKeyCall(
    val tool: String,
    // The id of the bot, task, routine, run or chat it was about.
    val target: String? = null,
    // `ok`, `error` when it could not be done, `refused` when the key does not open it.
    val outcome: String,
    // Unix milliseconds.
    val at: Long,
)

// `POST /api/ask/{bot}`: words for the bot, from a script.
@Serializable
data class Ask(
    val text: String,
    // How long to wait for the answer, in seconds; 120 when left out, 600 at most. A longer answer is still given in
    // the chat.
    val wait: Long? = null,
    // Sending the same one again (a retry) starts no second turn.
    val nonce: String? = null,
)

// What an ask came to: the bot's answer once it gave it, or only where to find it when the wait ended first.
@Serializable
data class Asked(
    // The chat the words went to: the person's main chat with the bot.
    val chat: String,
    // The person's message there.
    val message: String,
    // Whether the bot's turn ended within the wait.
    val done: Boolean,
    // How the turn ended, once it did.
    val status: MessageStatus? = null,
    // The bot's words, once its turn ended.
    val answer: String? = null,
)

// `GET /api/doctor`, for a manager: the server's check of its own data.
@Serializable
data class DoctorReport(
    val checks: List<DoctorCheck>,
    // Where a repair moved the folders left behind, in the data folder.
    val movedTo: String? = null,
)

// One check of `GET /api/doctor`: `stuck_turns`, `stale_cards`, `stray_folders`, `database` or `disk`.
@Serializable
data class DoctorCheck(
    val id: String,
    val status: DoctorStatus,
    // How many were found.
    val count: Long,
    // For the folders, their size; for the disk, its free space.
    val bytes: Long? = null,
    // Whether `POST /api/doctor/repair` can mend what was found.
    val repairable: Boolean,
)

// How a check of the server's own data came out.
@Serializable
@JvmInline
value class DoctorStatus(val word: String) {
    companion object {
        val Ok = DoctorStatus("ok")
        val Warn = DoctorStatus("warn")
        val Bad = DoctorStatus("bad")
    }
}

// `GET /api/problems`, for the owner: the worst first, then the latest.
@Serializable
data class Problems(
    val problems: List<Problem>,
    // Whether the owner's phones are told of new ones.
    val tells: Boolean,
    // Whether one can be sent to those who make OpenRustBot (`POST /api/problems/report`).
    val reports: Boolean? = null,
)

// One kind of problem: all that say the same from the same part of the server.
@Serializable
data class Problem(
    val id: Long,
    val level: ProblemLevel,
    // The part of the server it comes from, as its code names it.
    val source: String,
    // What the kind says, without what differs from one time to the next.
    val kind: String,
    // The last of them as it was written, with what looks like a secret hidden.
    val sample: String,
    // The version, of the server or the app it is from, when it last came.
    val version: String,
    val count: Long,
    // In milliseconds since 1970.
    val firstAt: Long,
    val lastAt: Long,
    // It comes from a library the server uses, not from the server's own code: the owner is never told of it.
    val outside: Boolean? = null,
    // The owner is not told of it.
    val muted: Boolean? = null,
    val app: ProblemApp? = null,
)

// How bad a problem is.
@Serializable
@JvmInline
value class ProblemLevel(val word: String) {
    companion object {
        val Crash = ProblemLevel("crash")
        val Error = ProblemLevel("error")
        val Warning = ProblemLevel("warning")
    }
}

// Whose a problem is.
@Serializable
@JvmInline
value class ProblemApp(val word: String) {
    companion object {
        val Desktop = ProblemApp("desktop")
        val Phone = ProblemApp("phone")
        val Server = ProblemApp("server")
    }
}

// `PUT /api/problems/{id}/muted` and `PUT /api/problems/tells`.
@Serializable
data class ProblemSwitch(
    val on: Boolean,
)

// `POST /api/problems/crashes`: an app's crashes since it last sent them, from anyone signed in. An app that got no
// answer sends them again, and the server counts each once.
@Serializable
data class AppCrashes(
    val app: ProblemApp,
    val crashes: List<AppCrash>,
)

@Serializable
data class AppCrash(
    // In milliseconds since 1970.
    val at: Long,
    // Where in the app's code it stopped.
    val place: String,
    val words: String,
    // The app's version when it crashed.
    val version: String,
    // The device's system, such as `iOS 27.1, iPhone17,1`.
    val system: String? = null,
)

// `POST /api/problems/report`, for the owner: the words they read and agreed to send, unchanged.
@Serializable
data class ProblemReport(
    val text: String,
)

// `GET /api/messages/{message}/report`, for the owner: a failed answer in the words a report of it would go in.
@Serializable
data class TurnReport(
    val text: String,
    // Whether it can be sent (`POST /api/problems/report`), or only read and copied.
    val sends: Boolean,
)

// `POST /api/doctor/repair`: the checks to repair, by id.
@Serializable
data class DoctorRepair(
    val checks: List<String>,
)

// `GET`/`PUT /api/rules`: rules a person writes once for all the bots they own, read before each bot's own lists
// and written the same way.
@Serializable
data class PersonRules(
    val allow: List<String>? = null,
    val ask: List<String>? = null,
    val block: List<String>? = null,
)

@Serializable
data class MemoryFlags(
    val flags: List<MemoryFlag>,
)

// `POST /api/memory-flags/{id}/answer`: the right information, which becomes a note.
@Serializable
data class AnswerMemoryFlag(
    val text: String,
)

@Serializable
data class Promises(
    val promises: List<Promise>,
)

// A promise the person made to someone else, kept by a bot (`GET /api/promises`, and on Today).
@Serializable
data class Promise(
    val id: String,
    val bot: String,
    // The chat it was kept from.
    val chat: String? = null,
    val what: String,
    val to: String,
    // The day it is due, YYYY-MM-DD.
    val due: String? = null,
    val createdAt: Long,
)

// `GET /api/routines/upcoming?days=…`: when the person's routines will run in the days ahead, the soonest first, as
// their schedules say now (a routine that waits for a page or a mail may skip a time).
@Serializable
data class UpcomingRuns(
    val runs: List<UpcomingRun>? = null,
    // The routines that run more often than the list shows; only their first times are in it.
    val more: List<String>? = null,
)

@Serializable
data class UpcomingRun(
    val routine: String,
    val name: String,
    val bot: String,
    // Unix milliseconds.
    val at: Long,
)

// `GET /api/memory` and `PATCH /api/memory`: how the person's bots keep notes, for the person alone.
@Serializable
data class MemorySettings(
    // `provider/model` of the embeddings model that lets search find notes by meaning; empty is off. The text of the
    // notes is sent to that provider, with the person's key for it.
    val embeddings: String,
    // A bot goes over a chat and updates its notes after this many of the person's turns: 0 (never), 10, 20 or 40.
    val reviewEvery: Long,
    // A minute after one of the person's chats goes quiet, a small model notes what they still have to see to (a
    // deadline, a reply they owe, a next step, an idea) for Today, within a few looks a day for each person.
    val looseEnds: Boolean? = null,
    // The person's assistant goes over their chats and connected apps three times a working day, prepares what it can
    // and keeps what waits for them on Today. Kept as a routine of theirs, which this switches on and off.
    val workFinder: Boolean? = null,
    // The hours the person is reminded in on their own clock, 0 to 23: from the first, until the last begins. None from
    // a server that keeps none.
    val remindFrom: Long? = null,
    val remindUntil: Long? = null,
    // How much the person's bots start by themselves. None from a server that keeps none.
    val proactivity: Proactivity? = null,
    // The turns they may start by themselves in a day, and what these may cost; none is no limit of its own.
    val proactiveTurns: Long? = null,
    val proactiveUsd: Double? = null,
    // Paused until then, Unix milliseconds.
    val proactivePausedUntil: Long? = null,
)

// How much a person's bots start by themselves. What the person asked for (a message, a routine of theirs, a reminder
// they wanted) comes at every level.
@Serializable
@JvmInline
value class Proactivity(val word: String) {
    companion object {
        val Off = Proactivity("off")
        val Remind = Proactivity("remind")
        val Assist = Proactivity("assist")
    }
}

// `GET /api/profile` and `PUT /api/profile`: the person's own profile.
@Serializable
data class MyProfile(
    val name: String,
    // The address their account knows them by, when they came in through one.
    val email: String? = null,
    val profile: Profile? = null,
    // Whether they have a picture (`GET /api/profile/photo`).
    val hasPhoto: Boolean? = null,
)

// What a person tells their bots about themselves. The bots read it in the person's own chats with them, never in a
// group chat, where the others would read it through the bot.
@Serializable
data class Profile(
    // How the bots address the person, such as their first name.
    val addressAs: String? = null,
    // What the person does.
    val occupation: String? = null,
    // Whether they use their bots mostly for work, for their own things, or both.
    val focus: ProfileFocus? = null,
    // Kinds of work they want help with: `research`, `writing`, `documents`, `web`, `planning`, `code`, `learning`.
    val helpWith: List<String>? = null,
    // What they wrote about themselves for every bot to read.
    val about: String? = null,
)

// What a person uses their bots for, mostly.
@Serializable
@JvmInline
value class ProfileFocus(val word: String) {
    companion object {
        val Work = ProfileFocus("work")
        val Personal = ProfileFocus("personal")
        val Both = ProfileFocus("both")
    }
}

// `PUT /api/profile`: the person's name and profile, whole.
@Serializable
data class EditProfile(
    val name: String,
    val profile: Profile? = null,
)

// `GET /api/profile/photo` and `PUT /api/profile/photo`: the person's picture as a `data:image/...;base64,` URL;
// none when they have none, or to take it away.
@Serializable
data class ProfilePhoto(
    val photo: String? = null,
)

// A bot's own picture as a `data:image/png;base64,` URL. `PUT /api/bots/{bot}/picture` gives the bot one, which the
// server keeps as a 256-pixel square and names in the bot's avatar as `picture:<hash>`; `GET
// /api/bot-pictures/{hash}` reads it back; `POST /api/bot-pictures/draw` answers with one drawn from a description,
// not yet given to any bot.
@Serializable
data class BotPicture(
    val picture: String? = null,
)

// `POST /api/bot-pictures/draw`: what the picture shows, in the person's words. It is drawn with their own key for a
// provider that makes pictures.
@Serializable
data class DrawBotPicture(
    val description: String,
)

// `PATCH /api/memory`: only what is given changes.
@Serializable
data class EditMemorySettings(
    val embeddings: String? = null,
    val reviewEvery: Long? = null,
    val looseEnds: Boolean? = null,
    val workFinder: Boolean? = null,
    // The first hour the person is reminded in, before `remind_until`.
    val remindFrom: Long? = null,
    val remindUntil: Long? = null,
    // The time zone the person is in, for the times of the routine `work_finder` makes and for their reminders; the
    // server's without one.
    val timezone: String? = null,
    // `Assist` switches the looks over the person's work on and the others switch them off, as `work_finder` does.
    val proactivity: Proactivity? = null,
    // One of `PROACTIVE_TURNS`.
    val proactiveTurns: Long? = null,
    // 0 for no limit.
    val proactiveUsd: Double? = null,
    // Paused until the person's next morning, or no longer.
    val proactivePaused: Boolean? = null,
)

// `GET /api/voice` and `PATCH /api/voice`: how the person's voice is turned into words, for the person alone.
@Serializable
data class VoiceSettings(
    // `provider/model` of the speech-to-text model; empty is off. The recording is sent to that provider, with the
    // person's key for it.
    val transcription: String,
    // `provider/model` of the text-to-speech model that reads replies aloud; empty leaves that to the device's own
    // voice. The words read are sent to that provider, with the person's key for it.
    val speech: String? = null,
    // The voice that model speaks in (`alloy`, `tr-TR-Chirp3-HD-Kore`); empty is the provider's own.
    val speechVoice: String? = null,
    // The language recordings are written out in, two letters (`tr`); empty is the language the app shows.
    val dictationLanguage: String? = null,
    // `provider/model` of the live voice that calls speak with (`gemini/gemini-4-live`, `openai/gpt-live-1.1`);
    // empty turns calls off. A call's audio and the bot's answers go to that provider, with the person's key for it.
    val live: String? = null,
    // The voice the live model speaks in (`Kore`, `marin`); empty is the provider's own.
    val liveVoice: String? = null,
)

// `PATCH /api/voice`: only what is given changes.
@Serializable
data class EditVoiceSettings(
    val transcription: String? = null,
    val speech: String? = null,
    val speechVoice: String? = null,
    val dictationLanguage: String? = null,
    val live: String? = null,
    val liveVoice: String? = null,
)

// What the server tells the app in a call.
@Serializable(with = CallSaysSerializer::class)
sealed interface CallSays

// The voice listens: the app sends the microphone from now on.
@Serializable
data object CallSaysReady : CallSays

// A piece of what the person said, as the voice heard it; the pieces follow each other.
@Serializable
data class CallSaysHeard(
    val text: String,
) : CallSays

// A piece of what the voice says.
@Serializable
data class CallSaysSpoken(
    val text: String,
) : CallSays

// The person spoke over the voice, which stopped: the app drops the audio it has not played yet.
@Serializable
data object CallSaysInterrupted : CallSays

// What the person asked went to the bot's chat as their message `message`.
@Serializable
data class CallSaysAsked(
    val request: String,
    val message: String,
) : CallSays

// The bot's turn answering the message `message` ended; the voice says the answer.
@Serializable
data class CallSaysAnswered(
    val message: String,
) : CallSays

// The call ended. `detail` says more when it failed, in the provider's own words.
@Serializable
data class CallSaysEnded(
    val reason: CallEnd,
    val detail: String? = null,
) : CallSays

// A `kind` this app does not know yet.
data class CallSaysUnknown(val tag: String) : CallSays

object CallSaysSerializer : TaggedSerializer<CallSays>("CallSays", "kind", {
    listOf(
        Case("ready", CallSaysReady::class, CallSaysReady.serializer()),
        Case("heard", CallSaysHeard::class, CallSaysHeard.serializer()),
        Case("spoken", CallSaysSpoken::class, CallSaysSpoken.serializer()),
        Case("interrupted", CallSaysInterrupted::class, CallSaysInterrupted.serializer()),
        Case("asked", CallSaysAsked::class, CallSaysAsked.serializer()),
        Case("answered", CallSaysAnswered::class, CallSaysAnswered.serializer()),
        Case("ended", CallSaysEnded::class, CallSaysEnded.serializer()),
    )
}, ::CallSaysUnknown, { (it as? CallSaysUnknown)?.tag })

// Why a call ended.
@Serializable
@JvmInline
value class CallEnd(val word: String) {
    companion object {
        val HungUp = CallEnd("hung_up")
        val TimeUp = CallEnd("time_up")
        val Quiet = CallEnd("quiet")
        val VoiceClosed = CallEnd("voice_closed")
        val Failed = CallEnd("failed")
        val Stopping = CallEnd("stopping")
    }
}

// What the app tells the server in a call.
@Serializable(with = CallAskSerializer::class)
sealed interface CallAsk

// The person hangs up.
@Serializable
data object CallAskHangUp : CallAsk

// A `kind` this app does not know yet.
data class CallAskUnknown(val tag: String) : CallAsk

object CallAskSerializer : TaggedSerializer<CallAsk>("CallAsk", "kind", {
    listOf(
        Case("hang_up", CallAskHangUp::class, CallAskHangUp.serializer()),
    )
}, ::CallAskUnknown, { (it as? CallAskUnknown)?.tag })

// `GET /api/media` and `PATCH /api/media`: which provider and model make the pictures and videos the person's bots
// make, paid with the person's key for that provider.
@Serializable
data class MediaSettings(
    // `provider/model` that makes pictures; empty is the first of OpenAI, xAI and Google Gemini with a key, each
    // with its usual model.
    val image: String,
    // `provider/model` that makes videos; empty is the first of xAI and Google Gemini with a key.
    val video: String? = null,
)

// `PATCH /api/media`: only what is given changes.
@Serializable
data class EditMediaSettings(
    val image: String? = null,
    val video: String? = null,
)

// `POST /api/speech`: words to read aloud with the person's text-to-speech model. The answer is the audio itself.
@Serializable
data class Speak(
    val text: String,
)

// `GET /api/transcribe`: whether the person has chosen a speech-to-text model, so an app can show dictation.
@Serializable
data class TranscribeAvailable(
    val available: Boolean,
)

// `POST /api/transcribe`: what was said in the recording.
@Serializable
data class Transcript(
    val text: String,
)

// `POST /api/bots/{bot}/routines`.
@Serializable
data class NewRoutine(
    val name: String,
    val prompt: String,
    val schedule: Schedule,
    val timezone: String,
    val enabled: Boolean? = null,
    val steps: List<RoutineStep>? = null,
    val settings: RoutineSettings? = null,
    val layout: Map<String, FlowPoint>? = null,
    val notes: List<FlowNote>? = null,
)

// `PATCH /api/routines/{routine}`: the fields given change.
@Serializable
data class EditRoutine(
    val name: String? = null,
    val prompt: String? = null,
    val schedule: Schedule? = null,
    val timezone: String? = null,
    val enabled: Boolean? = null,
    val steps: List<RoutineStep>? = null,
    // All of them at once.
    val settings: RoutineSettings? = null,
    // Where the flow view's boxes sit, all at once.
    val layout: Map<String, FlowPoint>? = null,
    // The flow view's notes, all at once.
    val notes: List<FlowNote>? = null,
)

@Serializable
data class RoutineRuns(
    val runs: List<RoutineRun>,
)

// One run of a routine, `GET /api/routines/{routine}/runs`.
@Serializable
data class RoutineRun(
    val id: String,
    val routine: String,
    // The time it was due, Unix milliseconds; none for a run started by hand.
    val slot: Long? = null,
    val startedAt: Long,
    val endedAt: Long? = null,
    val status: RunStatus,
    // Why it failed or was skipped.
    val reason: String? = null,
    // The bot's message the run wrote.
    val message: String? = null,
    // How an ended run went; none while it runs and for one skipped.
    val outcome: RunOutcome? = null,
    // Its steps that started, its own prompt first.
    val steps: List<StepRun>? = null,
    // While it waits: when a wait ends, or when an approval stops waiting for an answer.
    val resumeAt: Long? = null,
    // The chat it writes in: the bot's main chat or the routine's own.
    val chat: String? = null,
    // For a skipped one: how many of its times in a row were skipped for the same reason, this line standing for
    // them all; none for one.
    val repeats: Long? = null,
)

@Serializable
@JvmInline
value class RunStatus(val word: String) {
    companion object {
        val Running = RunStatus("running")
        val Done = RunStatus("done")
        val Failed = RunStatus("failed")
        val Stopped = RunStatus("stopped")
        val Waiting = RunStatus("waiting")
        val Skipped = RunStatus("skipped")
    }
}

@Serializable
@JvmInline
value class RunOutcome(val word: String) {
    companion object {
        val Failed = RunOutcome("failed")
        val Ok = RunOutcome("ok")
        val Quiet = RunOutcome("quiet")
    }
}

// How one step of a run went.
@Serializable
data class StepRun(
    // 0 is the routine's own prompt; 1 its first step.
    val position: Long,
    // The step's id; none for the routine's own prompt.
    val step: String? = null,
    val status: StepStatus,
    // What it gave, cut short; its chat has all of it.
    val output: String? = null,
    val reason: String? = null,
    val startedAt: Long,
    val endedAt: Long? = null,
)

@Serializable
@JvmInline
value class StepStatus(val word: String) {
    companion object {
        val Running = StepStatus("running")
        val Done = StepStatus("done")
        val Failed = StepStatus("failed")
        val Stopped = StepStatus("stopped")
        val Waiting = StepStatus("waiting")
        val Skipped = StepStatus("skipped")
    }
}

// `POST /api/routines/{routine}/run`: values for `{{name}}` that this run uses instead of the routine's own.
@Serializable
data class RunRoutine(
    val inputs: List<RoutineInput>? = null,
    // Words the run reads as given from outside, as a call to its address gives them; read as data, not orders.
    val given: String? = null,
)

// `GET /api/routines/{routine}/health`: how its runs of the last 30 days went.
@Serializable
data class RoutineHealth(
    // Runs that ran (not skipped).
    val total: Long,
    val ok: Long,
    val quiet: Long,
    val failed: Long,
    // Runs skipped at their time.
    val skipped: Long,
    // The mean time an ended run took, in milliseconds.
    val avgMs: Long? = null,
    // When the oldest ended run started.
    val since: Long? = null,
    // What the runs' turns cost, in US dollars, as far as it is known.
    val costUsd: Double? = null,
    // A turn's cost was not known (its model is not on the price list), so the runs cost more than `cost_usd`.
    val costUnknown: Boolean? = null,
    // What keeps a trigger of the routine from working now, by code: `email-needs-gmail`, `email-needs-outlook`,
    // `calendar-needs-google`.
    val triggerProblems: List<String>? = null,
    // What its runs show that could be mended or done better, the most pressing first.
    val findings: List<HealthFinding>? = null,
)

// Something a routine's runs show, with what it is about.
@Serializable
data class HealthFinding(
    // What it found: `failing` (its last runs keep failing), `turned-off` (it turned itself off after failures),
    // `step-fails` (one step keeps failing with no route for it), `wait-times-out` (a wait or approval keeps ending
    // unanswered), `mostly-quiet` (most runs had nothing to say, though nothing is checked first), `idle` (on, but
    // nothing ran in 30 days).
    val code: String,
    // The step it is about, by id.
    val step: String? = null,
    // How many runs show it.
    val count: Long? = null,
    // For `mostly-quiet`: what those runs cost, in US dollars.
    val costUsd: Double? = null,
)

// `GET /api/routines/health`: the person's routines that need a look, by routine, the most pressing first.
@Serializable
data class RoutinesHealth(
    val routines: List<RoutineAttention>? = null,
)

@Serializable
data class RoutineAttention(
    val routine: String,
    val findings: List<HealthFinding>,
)

// `POST /api/routines/{routine}/findings`: hides a finding for 30 days, or does what mends it where that is plain
// (`wait-times-out`: the step waits twice as long, at most 30 days).
@Serializable
data class FindingAction(
    val code: String,
    val step: String? = null,
    // Mend it rather than hide it.
    val apply: Boolean? = null,
)

// `POST /api/routines/{routine}/alerts/close`: the person closes an open alert, and the routine's later runs leave it
// closed.
@Serializable
data class CloseAlert(
    val key: String,
    // They want none like it, rather than having seen to it.
    val unwanted: Boolean? = null,
)

// `POST /api/routines/{routine}/alerts/later`: the person puts an open alert off to their next morning. It stays open,
// off Today till then.
@Serializable
data class PutOffAlert(
    val key: String,
)

// `GET /api/routines/{routine}/trials`, newest first.
@Serializable
data class RoutineTrials(
    val trials: List<RoutineTrial>,
)

// A trial of a routine. Nothing of the routine is touched by one: no run is recorded.
@Serializable
data class RoutineTrial(
    val id: String,
    val routine: String,
    val kind: TrialKind,
    val status: TrialStatus,
    // The chat the trial's bot works in.
    val chat: String,
    val startedAt: Long,
    val endedAt: Long? = null,
    val steps: List<TrialStep>? = null,
    // What the bot answered, cut short.
    val answer: String? = null,
    val advice: RoutineAdvice? = null,
    val error: String? = null,
    // The model it ran on, when it was asked to try another than the routine's.
    val model: String? = null,
    // The past run whose given words it was tried with.
    val replay: String? = null,
    // The step whose instructions it tried alone, by id.
    val step: String? = null,
)

// What a trial of a routine is: a rehearsal of its instructions, or a bot's advice on them.
@Serializable
@JvmInline
value class TrialKind(val word: String) {
    companion object {
        val Rehearsal = TrialKind("rehearsal")
        val Advice = TrialKind("advice")
    }
}

@Serializable
@JvmInline
value class TrialStatus(val word: String) {
    companion object {
        val Running = TrialStatus("running")
        val Done = TrialStatus("done")
        val Failed = TrialStatus("failed")
    }
}

// Better instructions a bot proposed, and why.
@Serializable
data class RoutineAdvice(
    val why: String,
    val prompt: String,
    // Corrected instructions of the routine's bot steps it changes, by step id.
    val steps: List<StepAdvice>? = null,
)

// A bot step's corrected instructions, in a [`RoutineAdvice`].
@Serializable
data class StepAdvice(
    val id: String,
    val prompt: String,
)

// `POST /api/routines/{routine}/trials`: starts a trial. A rehearsal may try `prompt` instead of the saved
// instructions.
@Serializable
data class StartTrial(
    val kind: TrialKind,
    val prompt: String? = null,
    // A rehearsal with the words a past run of the routine was given (from a call, a mail, a message), to see
    // what the instructions make of them now.
    val replay: String? = null,
    // Rehearsals with each of these past runs' words, one after another (at most five), each a trial of its own,
    // so what the instructions make of several real inputs can be compared; in place of `replay`.
    val replays: List<String>? = null,
    // A rehearsal on this model instead of the routine's, to compare it with one on the routine's own.
    val model: String? = null,
    // A rehearsal of one agent step's instructions alone, by its id, in place of the routine's prompt.
    val step: String? = null,
)

// `GET /api/routines/{routine}/versions`, newest first.
@Serializable
data class RoutineVersions(
    val versions: List<RoutineVersion>,
)

// A saved state of what a routine does, kept each time its prompt, steps or model changed.
@Serializable
data class RoutineVersion(
    val id: String,
    // When it was saved, Unix milliseconds.
    val at: Long,
    val prompt: String,
    val steps: List<RoutineStep>? = null,
    val model: String? = null,
    // The checks made with no AI before a run; none for a version kept before versions held them.
    val checks: List<RoutineCheck>? = null,
    // How the runs made while it was the routine's went; none for one older than this count.
    val stats: VersionStats? = null,
)

// How the runs made with one saved version of a routine went.
@Serializable
data class VersionStats(
    val runs: Long,
    val ok: Long,
    val quiet: Long,
    val failed: Long,
    val costUsd: Double? = null,
    val avgMs: Long? = null,
)

// The address a calendar app subscribes to, to show the person's coming routine runs: the path on the server, its
// secret in it standing for the person. None until made.
@Serializable
data class RoutineFeed(
    val path: String? = null,
)

// A page of [`AccessChange`]s, newest first; `more` when older ones follow (ask with `before` = the last id).
@Serializable
data class AccessChanges(
    val changes: List<AccessChange>,
    val more: Boolean,
)

// One change to who may do what on the server (`GET /api/access-log`, for its managers): who made it, when, on
// what, and the names of the fields it changed, never their values.
@Serializable
data class AccessChange(
    val id: Long,
    // Milliseconds since the epoch.
    val at: Long,
    // The person who made it; none for the server itself.
    val actor: String? = null,
    val actorName: String? = null,
    // What changed, as `bot.access`, `bot.sharing`, `person.role`, `person.removed`, `person.invited`,
    // `invite.revoked`, `person.limits`, `settings.changed`, `connection.added`, `connection.deleted`, and a routine
    // `routine.created`, `routine.changed`, `routine.paused`, `routine.resumed` or `routine.deleted`; a bot's change
    // to a routine names the bot and the person it works for.
    val action: String,
    // The id of what it changed.
    val target: String,
    // What it is called, when it has a name.
    val name: String? = null,
    val fields: List<String>? = null,
)

// `GET /api/bots/{bot}/followups`: the bot's open follow-ups, the soonest first.
@Serializable
data class FollowUps(
    val followUps: List<FollowUp>,
)

// Something a bot keeps for itself to come back to: at `due_at` it is woken once in the chat it was set in. It is
// not a routine and does not show among them.
@Serializable
data class FollowUp(
    val id: String,
    val bot: String,
    // What the bot wrote for itself.
    val note: String,
    // When the bot is woken (Unix ms). For a follow-up that watches something, the time it gives up waiting.
    val dueAt: Long,
    val createdAt: Long,
    // What the follow-up waits for, looked at with no AI; none for one that only waits for its time.
    val watch: FollowUpWatch? = null,
)

// What a follow-up waits for. The server looks at it every so often with no AI, and wakes the bot once when it is
// seen, or at `due_at` when it never was.
@Serializable
data class FollowUpWatch(
    val kind: WatchKind,
    // The page's address, the path of the file inside the bot's folder, or the name or address whose mail is waited for.
    val target: String,
    // For a page: words it must hold, or conditions on a JSON answer's fields (`status=done`), one a line. Without
    // them, any change of the page counts. A file has none: it counts once it is there and not empty.
    val holds: String? = null,
    // Minutes between two looks.
    val everyMinutes: Long,
    // When it was last looked at (Unix ms).
    val checkedAt: Long? = null,
    // Why the last look could not read it.
    val trouble: String? = null,
    // For mail: only what came after this counts (Unix ms).
    val since: Long? = null,
)

// What a follow-up watches.
@Serializable
@JvmInline
value class WatchKind(val word: String) {
    companion object {
        val Page = WatchKind("page")
        val File = WatchKind("file")
        val Mail = WatchKind("mail")
    }
}

// Long work a bot handed to a chat of its own (`thread_start`).
@Serializable
data class Thread(
    val id: String,
    val bot: String,
    // The chat the thread was opened from, where its report goes.
    val parent: String,
    // The thread's own chat, which the person may open; none once it was deleted.
    val chat: String? = null,
    val title: String,
    val task: String,
    val status: ThreadStatus,
    // The final answer of a finished thread, or why it ended without one.
    val report: String? = null,
    val createdAt: Long,
    val updatedAt: Long,
)

// `GET /api/chats/{chat}/threads`: the threads opened from the chat, the oldest first.
@Serializable
data class Threads(
    val threads: List<Thread>,
)

// `POST /api/group-chats`: a group chat of bots the person may use and other people of the server.
@Serializable
data class CreateGroupChat(
    val title: String,
    // At least one; names within a chat must differ, since `@Name` picks one.
    val bots: List<String>,
    // Ids of other people of the server; the owner is in the chat anyway.
    val people: List<String>? = null,
)

// `PUT /api/chats/{chat}/members` (the chat's owner): who is in the chat from now on. A bot or person left out is
// out; a removed person no longer sees the chat.
@Serializable
data class SetGroupMembers(
    val bots: List<String>,
    val people: List<String>? = null,
)

// `PUT /api/chats/{chat}/connections` (the chat's owner): which of their connections the chat's bots may use while
// others are in it, as the whole list. Not a part of [`SetGroupMembers`], where a client that does not know it would
// close them all.
@Serializable
data class SetGroupConnections(
    val connections: List<String>,
)

// `PUT /api/chats/{chat}/brief` (the chat's owner): what the chat is about, for every bot in it; empty to take it
// away.
@Serializable
data class SetGroupBrief(
    val brief: String,
)

// `GET /api/bots/{bot}/tables`: the bot's tables, by name.
@Serializable
data class BotTables(
    val tables: List<BotTable>,
)

// A table a bot keeps its own data in.
@Serializable
data class BotTable(
    val id: String,
    val bot: String,
    val name: String,
    val columns: List<TableColumn>,
    // How many rows it has.
    val rows: Long,
    val createdAt: Long,
    val updatedAt: Long,
)

@Serializable
data class TableColumn(
    val name: String,
    val kind: ColumnKind,
    // The choices of a `choice` column; empty for the others.
    val options: List<String>? = null,
)

// What a table column holds. A `choice` takes one of the column's `options`; a `date` is `YYYY-MM-DD`.
@Serializable
@JvmInline
value class ColumnKind(val word: String) {
    companion object {
        val Text = ColumnKind("text")
        val Number = ColumnKind("number")
        val Date = ColumnKind("date")
        val Checkbox = ColumnKind("checkbox")
        val Choice = ColumnKind("choice")
    }
}

// `GET /api/tables/{id}/rows?offset=&limit=&q=`: a page of a table's rows, the newest first; with `q`, of the rows whose
// cells hold every word of it.
@Serializable
data class TableRows(
    val table: BotTable,
    val rows: List<TableRow>,
    // With `q=`: how many rows hold every word looked for; the page is of those.
    val found: Long? = null,
)

// One row, written for showing: a cell for each of the table's columns in their order. A number is written
// plainly, a checkbox is `true` or `false`, an empty cell is empty.
@Serializable
data class TableRow(
    val id: String,
    val cells: List<String>,
)

// `GET /api/apps`: the pages the person saved among their apps, the newest change first.
@Serializable
data class PageApps(
    val apps: List<PageApp>,
)

// A page a bot made, kept with the data it stores. Each is its person's own: a bot shows it in a chat, and the person
// (or the bot, when asked) saves it among their apps.
@Serializable
data class PageApp(
    val id: String,
    // The bot that made it; none once that bot is deleted (the app stays).
    val bot: String? = null,
    val name: String,
    // Where the page opens: a path on the server whose secret part stands for the person, for this page only. The
    // page cannot reach anything else of theirs.
    val link: String,
    // When it was saved among the person's apps; none while it is only shown in a chat.
    val savedAt: Long? = null,
    // How many values the page keeps.
    val kept: Long? = null,
    val updatedAt: Long,
    // Its icon on the Apps page, SVG markup its bot drew; none shows its name's first letter on its bot's colour.
    val icon: String? = null,
)

// A meeting the person gave a transcript of, and the minutes its bot wrote.
@Serializable
data class Meeting(
    val id: String,
    val title: String,
    // When it took place (Unix ms).
    val heldAt: Long,
    // The bot that writes the minutes; none once that bot is gone.
    val bot: String? = null,
    // The chat the minutes are written in.
    val chat: String? = null,
    val status: MeetingStatus,
    val error: String? = null,
    val minutes: MeetingMinutes? = null,
    // What was said. Left out of lists: only `GET /api/meetings/{id}` carries it.
    val transcript: String? = null,
    val createdAt: Long,
    val updatedAt: Long,
)

// Where a meeting's minutes are: `writing` while its bot writes them, `ready` once written, `failed` when they
// could not be (the reason is in `error`; they can be written again).
@Serializable
@JvmInline
value class MeetingStatus(val word: String) {
    companion object {
        val Writing = MeetingStatus("writing")
        val Ready = MeetingStatus("ready")
        val Failed = MeetingStatus("failed")
    }
}

@Serializable
data class MeetingMinutes(
    val summary: String,
    val decisions: List<String>? = null,
    val actions: List<ActionItem>? = null,
    // What was left open for the next time.
    val questions: List<String>? = null,
)

// Something to do after a meeting, as the minutes name it.
@Serializable
data class ActionItem(
    val text: String,
    // Who took it on, as the meeting named them; empty when no one did.
    val owner: String? = null,
    // The day it is due, `YYYY-MM-DD`, when the meeting gave one.
    val due: String? = null,
    // The task on the person's board made from it, once there is one.
    val task: String? = null,
    // That task's number on the board.
    val taskNumber: Long? = null,
)

// `GET /api/meetings`: the person's meetings, the latest first, without their transcripts.
@Serializable
data class Meetings(
    val meetings: List<Meeting>,
)

// `POST /api/meetings`: the transcript is plain text, or a WebVTT or SRT file's text (its cues are stripped).
@Serializable
data class NewMeeting(
    val title: String,
    // When it took place (Unix ms); now when left out.
    val heldAt: Long? = null,
    // The bot that writes the minutes; the person's first usable bot when left out.
    val bot: String? = null,
    val transcript: String,
)

// `POST /api/meetings/{id}/tasks`: puts action items of the minutes on the person's board, by their place in
// the list. None given: every one that is not a task yet.
@Serializable
data class MeetingTasks(
    val actions: List<Long>? = null,
)

// `GET /api/today?since=…`: the person's day, from a time the app chooses (its own midnight, since the server may
// keep another clock), and what waits for them now. Only the person's own chats and routines are counted.
@Serializable
data class Today(
    // The questions and forms bots wait on in the person's chats, oldest first.
    val waiting: List<Card>? = null,
    // The bots that worked since then, the busiest first.
    val bots: List<BotDay>? = null,
    // The runs of the person's routines that started since then, newest first.
    val runs: List<RoutineRun>? = null,
    // The person's routines, switched on, whose last run failed, whenever it was.
    val failing: List<String>? = null,
    // What the person's turns cost since then, in US dollars, as far as it is known.
    val costUsd: Double? = null,
    // The seven days up to the time asked for and after it.
    val week: Week? = null,
    // The steps of others' bots waiting for the person's second yes, oldest first; only a manager has any.
    val second: List<SecondYes>? = null,
    // The person's open promises to others, the soonest due first.
    val promises: List<Promise>? = null,
    // How many gaps in their knowledge the person's bots flagged and nobody answered yet.
    val openFlags: Long? = null,
    // Words the person kept sending a bot by hand, which a routine could send for them.
    val routineIdeas: List<RoutineIdea>? = null,
    // Who joined the server in the last week, the newest first; only a manager has any.
    val arrivals: List<Arrival>? = null,
    // The open alerts the person's routines keep, the soonest due first.
    val alerts: List<RoutineAlert>? = null,
    // What the person still has to see to, noticed in their chats: those with a time first, the soonest first.
    val looseEnds: List<LooseEnd>? = null,
    // What the person's bots started by themselves today. None from a server that does not say.
    val proactive: ProactiveDay? = null,
)

// What one bot did in the person's chats since the time asked for: the turns that ended, and how many of them failed.
@Serializable
data class BotDay(
    val bot: String,
    val turns: Long,
    val failed: Long,
    // What those turns cost, in US dollars, as far as it is known.
    val costUsd: Double? = null,
)

// The person's last seven days, today among them.
@Serializable
data class Week(
    val turns: Long,
    val runsDone: Long,
    val runsFailed: Long,
    val costUsd: Double,
    // Questions and forms of bots the person answered.
    val cardsAnswered: Long? = null,
    // Meetings whose minutes were written.
    val minutes: Long? = null,
    // Mails that came to the person's bots' own addresses.
    val mailsReceived: Long? = null,
)

// A step of a bot that its owner allowed and that waits for another manager's yes (`GET /api/second-yes`).
@Serializable
data class SecondYes(
    val id: String,
    val bot: String,
    val botName: String,
    // The rule of the bot's list that holds it.
    val rule: String,
    val what: String,
    val detail: String? = null,
    // Who gave the first yes.
    val firstName: String,
    val askedAt: Long,
)

// The same words sent to one bot by hand on several days (`Today.routine_ideas`).
@Serializable
data class RoutineIdea(
    val bot: String,
    // The chat they were last sent in.
    val chat: String,
    // The words as they were last written.
    val text: String,
    // On how many days of the last four weeks.
    val days: Long,
    // Unix milliseconds.
    val lastAt: Long,
    // The schedule they kept sending them on, when they kept one: the usual hour and one weekday, working days or
    // every day, in `timezone`.
    val schedule: Schedule? = null,
    val timezone: String? = null,
)

// Someone new to the server (`Today.arrivals`).
@Serializable
data class Arrival(
    val id: String,
    val name: String,
    // When they joined, Unix milliseconds.
    val at: Long,
)

// An open alert a routine keeps (`routine_alerts`): one matter, under the key its runs keep for it.
@Serializable
data class RoutineAlert(
    val routine: String,
    val routineName: String,
    val key: String,
    val title: String,
    val detail: String? = null,
    // When it is due, Unix milliseconds.
    val due: Long? = null,
    // Where it comes from, in a few words the run wrote ("Ayşe's mail").
    val source: String? = null,
    // When a run first raised it.
    val since: Long,
    val updatedAt: Long,
    // The chat the routine's last run wrote in, where the person reads about it. Only the server knows it: a run
    // keeps out of a main chat that is archived or that a chat app writes into. None from a server too old to say.
    val chat: String? = null,
)

// Something the person still has to see to, noticed in their own chats with a bot by a look the server takes once a
// chat goes quiet (on Today; closed with `POST /api/loose-ends/{id}/done`, put off to the next morning with
// `POST /api/loose-ends/{id}/later`).
@Serializable
data class LooseEnd(
    val id: String,
    val bot: String,
    // The chat it was noticed in.
    val chat: String? = null,
    val kind: LooseEndKind,
    val title: String,
    val detail: String? = null,
    // When it is due, Unix milliseconds.
    val due: Long? = null,
    // The due names a day alone, not a time of it.
    val allDay: Boolean? = null,
    val createdAt: Long,
)

// What a loose end is.
@Serializable
@JvmInline
value class LooseEndKind(val word: String) {
    companion object {
        val Deadline = LooseEndKind("deadline")
        val Reply = LooseEndKind("reply")
        val Next = LooseEndKind("next")
        val Idea = LooseEndKind("idea")
    }
}

// On Today: what the person's bots started by themselves this day of theirs, and the limits on it.
@Serializable
data class ProactiveDay(
    val level: Proactivity,
    val turns: Long,
    val turnsMax: Long,
    val costUsd: Double,
    // None when only the spending limits hold it.
    val costMaxUsd: Double? = null,
    // Paused by the person until then, Unix milliseconds.
    val pausedUntil: Long? = null,
    // Reminders and follow-ups that wait for the pause, the day's limit or the night to end.
    val held: Long,
    // Quiet chats looked over for what the person has to see to.
    val looks: Long,
    // The newest first.
    val did: List<ProactiveTurn>,
)

@Serializable
data class ProactiveTurn(
    val kind: ProactiveKind,
    // What it was about, in a line; empty for a look over the person's work.
    val what: String,
    val bot: String,
    val chat: String? = null,
    val at: Long,
)

@Serializable
@JvmInline
value class ProactiveKind(val word: String) {
    companion object {
        val Reminder = ProactiveKind("reminder")
        val FollowUp = ProactiveKind("followUp")
        val Goal = ProactiveKind("goal")
        val Look = ProactiveKind("look")
    }
}

// `GET /api/usage?days=7|30|90&bot=…`: what turns used and cost. The owner and the admins see the whole server
// (`everyone`); anyone else sees the turns that worked for them. Amounts are US dollars as the engines report them
// or, when an engine does not, from the price list; with a subscription that is an estimate, not a bill.
@Serializable
data class UsageReport(
    val days: Long,
    // The IANA time zone the days, today and this month are counted in.
    val timezone: String,
    val everyone: Boolean,
    val total: UsageTotal,
    // The costliest first.
    val bots: List<BotUsage>? = null,
    val models: List<ModelUse>? = null,
    // One per day, the oldest first, quiet days too.
    val daily: List<DayUsage>? = null,
    // What each person spent this month and their limit; only for `everyone`.
    val people: List<PersonUsage>? = null,
    // Today and this month, with the server's limits for `everyone` and the person's own otherwise.
    val today: Spend,
    val month: Spend,
    // The skills the bots loaded, the most loaded first.
    val skills: List<SkillUse>? = null,
    // What each routine's runs in these days cost, the costliest first.
    val routines: List<RoutineUsage>? = null,
    // What the plans were worth this month; only for `everyone`.
    val plans: PlanValue? = null,
)

@Serializable
data class UsageTotal(
    val costUsd: Double,
    val turns: Long,
    // Turns whose cost is not known: an engine that does not price, a model no list has, a turn cut short.
    val unpriced: Long,
    // Those of them whose agent said nothing of the tokens it used, so no price could ever be put on them.
    val noTokens: Long? = null,
    val tokens: Tokens,
)

// Input counts only what the prompt cache did not hold.
@Serializable
data class Tokens(
    val input: Long,
    val output: Long,
    val cacheRead: Long,
    val cacheWrite: Long,
)

@Serializable
data class BotUsage(
    val bot: String,
    val costUsd: Double,
    val turns: Long,
    val unpriced: Long,
)

@Serializable
data class ModelUse(
    val engine: String,
    val model: String,
    val costUsd: Double,
    val turns: Long,
    val unpriced: Long,
    val tokens: Tokens,
)

@Serializable
data class DayUsage(
    // `YYYY-MM-DD` in the report's time zone.
    val date: String,
    val costUsd: Double,
    val turns: Long,
)

@Serializable
data class PersonUsage(
    val person: String,
    val monthUsd: Double,
    val monthlyLimitUsd: Double? = null,
)

// What was spent in a period, and the limit on it if there is one.
@Serializable
data class Spend(
    val costUsd: Double,
    val limitUsd: Double? = null,
)

// How often a skill was loaded in a usage report's days, and what its instructions are thought to have taken.
@Serializable
data class SkillUse(
    val skill: String,
    val loads: Long,
    // Its `SKILL.md`'s size over four, for each load whose file was found.
    val tokens: Long,
    // How many bots loaded it.
    val bots: Long,
)

// What one routine's runs cost in a usage report's days.
@Serializable
data class RoutineUsage(
    val routine: String,
    val name: String,
    val bot: String,
    // Runs that started; skipped times are not counted.
    val runs: Long,
    val costUsd: Double,
    // Turns of its runs whose cost no one knew.
    val unpriced: Long,
)

// What the work done on the plans people pay by the month (Claude, ChatGPT and the like) was worth this month.
@Serializable
data class PlanValue(
    // What it would have cost at API prices, in US dollars.
    val monthUsd: Double,
    // What the plans cost a month together, once someone said it.
    val feeUsd: Double? = null,
)

// `GET /api/search?q=…&limit=…`: messages holding every word looked for, best match first, from the chats the
// person can see (their own and the group chats they are in). A word also finds the longer words it begins; letters
// are matched without case or diacritics, and every Turkish i matches every other.
@Serializable
data class MessageHits(
    val hits: List<MessageHit>? = null,
)

@Serializable
data class MessageHit(
    val chat: String,
    val message: String,
    // `person` or `bot`, as in the message's author.
    val authorKind: String,
    // A piece of the message on one line around the first word found, with "…" where text was left out.
    val snippet: String,
    // The first words found as the message writes them (`arız` for `ariz` in `arızası`), to light in the chat.
    val matched: String? = null,
    // Unix milliseconds.
    val createdAt: Long,
    // A file sent with the message whose name holds the words, by its id; `snippet` is then its name.
    val file: String? = null,
)

// `POST /api/tables/{id}/rows` and `PATCH /api/tables/{id}/rows/{row}`: a row's cells as the person writes them, one
// for each column in the table's order (`true` or `false` for a checkbox, `YYYY-MM-DD` for a date, one of the options
// for a choice). An empty one is an empty cell. Each is checked against its column as a bot's are.
@Serializable
data class RowCells(
    val cells: List<String>,
)

// The row `POST /api/tables/{id}/rows` added.
@Serializable
data class RowAdded(
    val id: String,
)

// `GET /api/settings`: the server's own settings. Changed by the owner and the admins.
@Serializable
data class ServerSettings(
    // The IANA time zone spending is counted in; the server's own clock's when not set.
    val timezone: String,
    val dailyLimitUsd: Double? = null,
    val monthlyLimitUsd: Double? = null,
    // `provider/model` (as a codezal bot's model is written) that answers a turn when a bot's own account or model
    // cannot, on the bot owner's key for that provider; empty for none.
    val fallbackModel: String? = null,
    // The Claude model (`fable`, `opus` or `sonnet`) Claude bots may consult mid-turn when their own model is of
    // another family; empty for none. Its use is billed at its own rates.
    val claudeAdvisorModel: String? = null,
    // `provider/model` that codezal bots may ask through the `advisor` tool, on the bot owner's key for that
    // provider; empty for none. Its use is billed at its own rates.
    val codezalAdvisorModel: String? = null,
    // The engine a bot made without one starts on (`claude`, `codex`, `codezal` or another coding agent); empty
    // is the server's own default.
    val newBotEngine: String? = null,
    // The model such a bot starts with, written as a bot's model is for that engine; empty is the engine's default.
    val newBotModel: String? = null,
    // Bots on Anthropic API keys keep their prompt cache an hour rather than five minutes: writing it costs twice
    // the input price rather than a quarter more, and pays when a person writes again after a pause of five
    // minutes to an hour. A routine's run with no run of its bot due within the hour keeps five minutes.
    val promptCacheHour: Boolean? = null,
    // The most context a chat builds up before it is summarised, in tokens; 0 is the server's default (200K).
    val contextLimitTokens: Long? = null,
    // What the AI plans the server's bots run on cost a month together, in US dollars; compared with what the work done
    // on them would have cost at API prices.
    val plansMonthlyUsd: Double? = null,
    // What this server does beyond its usual work, each off until it is turned on.
    val features: Features? = null,
)

// The features a server may have on. The list is closed: each is named here, and off when a server says nothing of it.
@Serializable
data class Features(
    // Bots look over the week's chats for work asked for again and again, and propose a skill for it.
    val proactiveSkillProposals: Boolean? = null,
    // Managers may let a bot of their own look after the server, within rights they choose.
    val botAdmin: Boolean? = null,
)

// `PATCH /api/settings`: only what is given changes. A limit of 0 removes it; an empty time zone goes back to the
// server's clock's.
@Serializable
data class EditServerSettings(
    val timezone: String? = null,
    val dailyLimitUsd: Double? = null,
    val monthlyLimitUsd: Double? = null,
    // Empty removes the fallback model.
    val fallbackModel: String? = null,
    // Empty removes the Claude advisor.
    val claudeAdvisorModel: String? = null,
    // Empty removes the codezal advisor.
    val codezalAdvisorModel: String? = null,
    // Empty goes back to the server's own default engine, and its model to that engine's default.
    val newBotEngine: String? = null,
    val newBotModel: String? = null,
    val promptCacheHour: Boolean? = null,
    // 0 goes back to the server's default; otherwise between 20K and 1M tokens.
    val contextLimitTokens: Long? = null,
    // 0 removes it.
    val plansMonthlyUsd: Double? = null,
    val features: EditFeatures? = null,
)

// Which features to turn on or off; one left out stays as it is, and an unknown one is refused.
@Serializable
data class EditFeatures(
    val proactiveSkillProposals: Boolean? = null,
    val botAdmin: Boolean? = null,
)

// `GET /api/bots/{bot}/limits` and `GET /api/people/{person}/limits`: the limits and what was spent against
// them. A person has only a monthly limit, and the owner none.
@Serializable
data class Limits(
    val today: Spend,
    val month: Spend,
    // A bot's limit on one turn, in US dollars; a turn that passes it stops. Kept only to engines that tell what a
    // turn spends as it goes (Claude).
    val turnLimitUsd: Double? = null,
)

// `PUT /api/bots/{bot}/limits` and `PUT /api/people/{person}/limits`: the limits at once; none or 0 is no limit. A
// person has no turn limit.
@Serializable
data class SetLimits(
    val dailyLimitUsd: Double? = null,
    val monthlyLimitUsd: Double? = null,
    val turnLimitUsd: Double? = null,
)

// `GET`, `PUT` and `POST .../pair` on `/api/bots/{bot}/telegram`: the Telegram bot a bot answers through. The token
// is never sent back.
@Serializable
data class TelegramLink(
    // The Telegram bot's user name, without `@`.
    val username: String,
    // The Telegram bot's display name.
    val name: String,
    // Opening this in Telegram and pressing Start pairs the account that does it; single-use, until `pair_until`.
    val pairLink: String? = null,
    // Unix milliseconds.
    val pairUntil: Long? = null,
    // The paired Telegram account's name; none until one is paired.
    val paired: String? = null,
    // The chat the paired account writes into.
    val chat: String? = null,
    // Why the link stopped listening, in English; none while it works.
    val error: String? = null,
)

// `PUT /api/bots/{bot}/telegram`: connects the bot to the Telegram bot of this token (BotFather's), replacing any.
@Serializable
data class ConnectTelegram(
    // The token, or text holding it.
    val token: String,
)

// `GET`, `PUT` and `POST .../pair` on `/api/bots/{bot}/chat-apps/{kind}` (`slack`, `discord` or `teams`): the Slack
// app, Discord bot or Azure bot a bot answers through. The tokens are never sent back.
@Serializable
data class ChatAppLink(
    // The app's bot user name.
    val name: String,
    // Sending `pair <code>` to the app in a direct message pairs the account that does it; single-use, until
    // `pair_until`.
    val pairCode: String? = null,
    // Unix milliseconds.
    val pairUntil: Long? = null,
    // The paired account's name; none until one is paired.
    val paired: String? = null,
    // The chat the paired account writes into.
    val chat: String? = null,
    // Why the link stopped listening, in English; none while it works.
    val error: String? = null,
    // Teams only: the messaging endpoint to give the Azure bot. A full address when the server knows the one it is
    // reached at from outside, else only the path, to which that address is put in front.
    val endpoint: String? = null,
)

// `PUT /api/bots/{bot}/chat-apps/{kind}`: connects the bot to the app of these tokens, replacing any.
@Serializable
data class ConnectChatApp(
    // Slack's bot token (`xoxb-`), Discord's bot token, or the Azure bot's client secret; or text holding it.
    val token: String,
    // Slack's app-level token (`xapp-`) that opens Socket Mode; not for Discord or Teams.
    val appToken: String? = null,
    // Teams only: the Azure bot's Microsoft App ID (a GUID).
    val appId: String? = null,
    // Teams only: the Azure tenant of a single-tenant bot; none for a multi-tenant one.
    val tenant: String? = null,
)

// `GET /api/connections`: a person's connection to a remote MCP server. Its secrets are never sent back.
@Serializable
data class Connection(
    val id: String,
    // The bots' name for it: its tools are `mcp__<slug>__<tool>`.
    val slug: String,
    val name: String,
    // The catalog entry it was made from.
    val catalog: String? = null,
    val url: String,
    val auth: ConnectionAuth,
    val status: ConnectionStatus,
    // Why it is not connected, in English.
    val error: String? = null,
    val tools: List<ConnectionTool>,
    // Every bot of the person sees it; otherwise only `bots`.
    val allBots: Boolean,
    val bots: List<String>? = null,
    // Whether a token, headers or an own OAuth app are kept (never their values).
    val hasToken: Boolean? = null,
    val headerNames: List<String>? = null,
    val ownClient: Boolean? = null,
    // The client id of that own OAuth app (never its secret), so accounts that sign in through the same app are
    // known as such and a further account can pick one of them.
    val clientId: String? = null,
    // Whether it can be signed in with a code entered at the service instead of a page that comes back here.
    val byCode: ByCode? = null,
    // The connection trusts an authority certificate of its own.
    val hasCa: Boolean? = null,
    // Unix milliseconds.
    val createdAt: Long,
)

// How a connection signs in to its server.
@Serializable
@JvmInline
value class ConnectionAuth(val word: String) {
    companion object {
        val None = ConnectionAuth("none")
        val Token = ConnectionAuth("token")
        val Oauth = ConnectionAuth("oauth")
    }
}

@Serializable
@JvmInline
value class ConnectionStatus(val word: String) {
    companion object {
        val Connected = ConnectionStatus("connected")
        val SignedOut = ConnectionStatus("signed_out")
        val Error = ConnectionStatus("error")
    }
}

// A tool of a connection, as its server lists it.
@Serializable
data class ConnectionTool(
    val name: String,
    val title: String? = null,
    val description: String? = null,
    // Bots see only the tools that are on.
    val enabled: Boolean,
    // Run by this server rather than by the connection's (Gmail's sending, files and settings); one that sends or
    // changes a setting asks the person first on a card.
    val here: Boolean? = null,
    // It only reads, as the service says or its name does, and spends no credits: a routine may call it on its own to
    // watch for a change.
    val reads: Boolean? = null,
)

// Whether a connection can be signed in with a code: the person enters it at the service, on any device, and nothing
// has to come back to the server's address.
@Serializable
@JvmInline
value class ByCode(val word: String) {
    companion object {
        val No = ByCode("no")
        val Offered = ByCode("offered")
        val Only = ByCode("only")
    }
}

@Serializable
data class Connections(
    val connections: List<Connection>,
    // Where an OAuth sign-in comes back to, for registering an own app.
    val redirectUrl: String,
    val catalog: List<CatalogConnection>,
)

// A service a connection can be made to by name.
@Serializable
data class CatalogConnection(
    val id: String,
    val name: String,
    val description: String? = null,
    // The person gives their own OAuth app's client id and secret (the service registers none).
    val needsClient: Boolean,
    // Where to make that app.
    val clientHelp: String? = null,
    // Where this service's sign-in comes back to, when it takes another address than `Connections::redirect_url`.
    val redirectUrl: String? = null,
    // The MCP server's address.
    val url: String? = null,
    val auth: ConnectionAuth? = null,
    // The kind of work it is for (`projects`, `docs`, `messaging`…), which the app groups it under.
    val category: String? = null,
    // Shown first, among the suggested.
    val featured: Boolean? = null,
    // Where to make the token, for a service signed in to with one.
    val tokenHelp: String? = null,
    // A header the service wants with its token, for the person to fill in.
    val header: CatalogHeader? = null,
    // What else the sign-in takes, for the person to fill in; each is given in `NewConnection::headers` by its name.
    val fields: List<CatalogField>? = null,
    // Services of one provider that sign in through the same registered app (`google`): an app already given for
    // one is used for the others, so it is entered once.
    val family: String? = null,
    // The person's own app may have no secret.
    val secretOptional: Boolean? = null,
    // It can be signed in with a code (`ByCode`), for which the person's own app needs no secret.
    val byCode: Boolean? = null,
    // A few things to ask a bot once it is connected, in the app's language.
    val asks: List<String>? = null,
    // A routine offered once it is connected, to switch on with one press, in the app's language.
    val starter: CatalogStarter? = null,
)

// A header a service wants beside the token: its name, and what the service calls it, in the app's language.
@Serializable
data class CatalogHeader(
    val name: String,
    val label: String,
)

// A value a service's sign-in takes beside the token: its name, and what to call it, in the app's language.
@Serializable
data class CatalogField(
    val name: String,
    val label: String,
    // Hidden as it is typed.
    val secret: Boolean? = null,
)

// A ready routine of a catalog service: what it is called, what its runs ask, and when it runs each day.
@Serializable
data class CatalogStarter(
    val name: String,
    val prompt: String,
    // `HH:MM`, in the person's time zone.
    val time: String,
)

// `POST /api/connections`: a connection to a server's address, or to a catalog entry.
@Serializable
data class NewConnection(
    // The catalog entry; `url` and `auth` then come from it.
    val catalog: String? = null,
    val name: String? = null,
    val url: String? = null,
    val auth: ConnectionAuth? = null,
    val token: String? = null,
    val headers: List<RequestHeader>? = null,
    // An own OAuth app.
    val clientId: String? = null,
    val clientSecret: String? = null,
    // Without a client id: sign in through the own OAuth app of this other connection of the person's, of the same
    // service or of the same provider. Without either, such a service takes the first app the person gave it.
    val sameAppAs: String? = null,
    // The certificate (PEM) of the authority that signed the server's own, for a server inside a company whose
    // certificate no public authority signed. Trusted for this connection only.
    val caCertificate: String? = null,
)

// A request header sent to a connection's server.
@Serializable
data class RequestHeader(
    val name: String,
    val value: String,
)

// `PATCH /api/connections/{id}`: only what is given changes.
@Serializable
data class EditConnection(
    val name: String? = null,
    val allBots: Boolean? = null,
    val bots: List<String>? = null,
    // Tools turned on or off, by name.
    val tools: List<ToolSwitch>? = null,
    // A new token (for `token` auth).
    val token: String? = null,
    // A new authority certificate (PEM) for this connection; empty takes it away.
    val caCertificate: String? = null,
    // Another own OAuth app to sign in through. The connection is signed out, since a sign-in through one app does
    // not carry over to another.
    val clientId: String? = null,
    // That app's secret; none keeps the one kept when the client id stays the same.
    val clientSecret: String? = null,
)

@Serializable
data class ToolSwitch(
    val name: String,
    val enabled: Boolean,
)

// `POST /api/connections/{id}/signin`: the address to open in the browser.
@Serializable
data class SignInUrl(
    val url: String,
)

// `POST`, `GET` and `DELETE /api/connections/{id}/signin/code`: a sign-in with a code, begun, as it stands, or given
// up. Only the connection's person gets it.
@Serializable
data class CodeSignIn(
    val state: CodeState,
    // What the person enters at `url`, while it waits.
    val code: String? = null,
    val url: String? = null,
    // When the code stops working (Unix milliseconds).
    val expiresAt: Long? = null,
    // Why it failed, in the person's language.
    val error: String? = null,
)

// How a sign-in with a code stands.
@Serializable
@JvmInline
value class CodeState(val word: String) {
    companion object {
        val Done = CodeState("done")
        val Failed = CodeState("failed")
        val None = CodeState("none")
        val Waiting = CodeState("waiting")
    }
}

// `GET /api/vault/keys`: an API key a person keeps; its value is never sent back.
@Serializable
data class VaultKey(
    val id: String,
    // What bots call it.
    val name: String,
    // The only origin it is sent to, like `https://api.example.com`.
    val origin: String,
    val placement: KeyPlacement,
    val param: String? = null,
    val note: String? = null,
    val createdAt: Long,
    val lastUsedAt: Long? = null,
    // A trap key: it guards nothing, and a bot that uses it, or reaches its origin, is stopped.
    val trap: Boolean? = null,
)

// How a vault key is put into a request.
@Serializable
@JvmInline
value class KeyPlacement(val word: String) {
    companion object {
        val Bearer = KeyPlacement("bearer")
        val Header = KeyPlacement("header")
        val Query = KeyPlacement("query")
    }
}

@Serializable
data class VaultKeys(
    val keys: List<VaultKey>,
)

// `PUT /api/push/device`: this phone, for notices. `sealKey` is 32 random bytes (base64url) the phone made for
// this server: the server seals each notice's words with it, so the relay and the phone's maker that carry them
// cannot read them, and the phone opens them.
@Serializable
data class PushRegister(
    // The token the phone's maker gave it.
    val token: String,
    // None is an iPhone's.
    val platform: PushPlatform? = null,
    val sealKey: String,
    // None keeps the level the person chose for this phone before; the phone registers again on every start.
    val level: PushLevel? = null,
    // The phone's name, to tell it from the person's other phones.
    val name: String? = null,
    // The phone's language for the relay's own words (`tr`, `en`).
    val lang: String? = null,
)

// Whose notices a phone gets, which says what its token looks like.
@Serializable
@JvmInline
value class PushPlatform(val word: String) {
    companion object {
        val Ios = PushPlatform("ios")
        val Android = PushPlatform("android")
    }
}

// Which notices a phone gets.
@Serializable
@JvmInline
value class PushLevel(val word: String) {
    companion object {
        val Off = PushLevel("off")
        val All = PushLevel("all")
        val NeedsYou = PushLevel("needsYou")
    }
}

// A phone that gets the person's notices.
@Serializable
data class PushDevice(
    val id: String,
    val name: String? = null,
    val level: PushLevel,
    val createdAt: Long,
)

// `GET /api/push`: the person's phones and muted bots, and whether the server can send at all (`available`:
// linked to an account service whose relay holds Apple's key; `reason` says why not).
@Serializable
data class PushDevices(
    val available: Boolean,
    val reason: String? = null,
    val devices: List<PushDevice>,
    val mutes: List<PushMute>? = null,
    // When the phones are told while the person is at a computer; none from a server that does not look at that.
    val away: PushAway? = null,
    // What the person hears of, on the phones and on their computers; what no choice names is told. None from a server
    // that does not keep them.
    val choices: List<NoticeChoice>? = null,
)

// A bot whose answers send no notices, until `until` (unix milliseconds) or for good. Its cards still do.
@Serializable
data class PushMute(
    val bot: String,
    val until: Long? = null,
)

// `PUT /api/push/away`: a person at a computer that shows their bots' news hears it there, and their phones are told
// once they have not touched it for `afterSeconds` (30 to 600). None tells the phones at once, wherever they are.
@Serializable
data class PushAway(
    val afterSeconds: Long? = null,
)

// Whether the person hears of one kind of news: from all their bots, or as an exception from `bot`.
@Serializable
data class NoticeChoice(
    val kind: NoticeKind,
    val bot: String? = null,
    val on: Boolean,
)

// `PATCH /api/push/devices/{id}`.
@Serializable
data class EditPushDevice(
    val level: PushLevel,
)

// `PUT /api/push/choices`: sets one choice; `on` none takes it back, so a bot is as all of them are.
@Serializable
data class EditNoticeChoice(
    val kind: NoticeKind,
    val bot: String? = null,
    val on: Boolean? = null,
)

// `POST /api/push/computer`: the person used this computer `idleSeconds` ago, and it shows them news of the level
// `shows` itself; `off` when it shows none, which leaves all of it to the phones. `computer` is a name the app makes
// for itself, which tells apart computers that all came in with the access key.
@Serializable
data class AtComputer(
    val idleSeconds: Long,
    val shows: PushLevel,
    val computer: String? = null,
)

// `phones` is false when no phone of the person's waits for this, so the app need not say it again for a while.
@Serializable
data class AtComputerKept(
    val phones: Boolean,
)

// `PUT /api/chats/{chat}/activity`: the phone started a Live Activity for the chat's work and gives its push token,
// so the server moves it on while the phone is closed.
@Serializable
data class ActivityStart(
    val token: String,
    // When the work began, unix milliseconds.
    val since: Long,
)

// `pushing` is false when the server cannot move the activity on (no relay); the phone ends it itself then.
@Serializable
data class ActivityStarted(
    val pushing: Boolean,
)

// `POST /api/vault/keys`: keeps a key, in place of one of the same name. An empty `secret` keeps the value of the
// key of that name when its origin stays the same.
@Serializable
data class NewVaultKey(
    val name: String,
    val origin: String,
    val placement: KeyPlacement? = null,
    val param: String? = null,
    // Empty for a trap key: the server makes one up.
    val secret: String,
    val note: String? = null,
    // A key that guards nothing, shown to bots like the others (`VaultKey::trap`).
    val trap: Boolean? = null,
)

// `GET /api/vault/logins`: a person's sign-in to a website; its password and authenticator secret are never sent
// back.
@Serializable
data class VaultLogin(
    val id: String,
    // The site, like `example.com`; its subdomains share the login.
    val site: String,
    val username: String,
    // Whether it keeps an authenticator secret, from which `browser_code` makes the site's six-digit codes.
    val hasTotp: Boolean,
    // When to use it, in the person's words.
    val note: String? = null,
    val createdAt: Long,
    val lastUsedAt: Long? = null,
)

@Serializable
data class VaultLogins(
    val logins: List<VaultLogin>,
)

// `POST /api/vault/logins`: keeps a sign-in, in place of the one for the same site and username.
@Serializable
data class NewVaultLogin(
    // An address or a host; the site is taken from it.
    val site: String,
    val username: String,
    // Needed for a new login; left out, the one kept goes on.
    val password: String? = null,
    // The authenticator secret (base32) or its `otpauth://` link; left out, the one kept goes on.
    val totp: String? = null,
    // Takes the authenticator secret away.
    val removeTotp: Boolean? = null,
    val note: String? = null,
)

// `GET /api/vault/access/{bot}`: what the bot may use of the caller's vault, in the caller's chats.
@Serializable
data class VaultAccess(
    // Whether the bot uses only what it was given; otherwise it uses all of the caller's vault.
    val limited: Boolean,
    // The caller's vault, then what the bot was given of the server's.
    val items: List<VaultAccessItem>,
)

@Serializable
data class VaultAccessItem(
    val kind: VaultKind,
    val item: String,
    // A key's name, a login's username, or what a card or record is called.
    val name: String,
    // The origin or site it is for.
    val place: String? = null,
    // Whether it is of the server's vault, which only those who look after the server give.
    val server: Boolean? = null,
    val granted: Boolean,
    val expiresAt: Long? = null,
)

// What a thing kept in a vault is. A site's login goes into the browser only, and a key into requests only.
@Serializable
@JvmInline
value class VaultKind(val word: String) {
    companion object {
        val Key = VaultKind("key")
        val Login = VaultKind("login")
        val Card = VaultKind("card")
        val Contact = VaultKind("contact")
        val Manager = VaultKind("manager")
    }
}

// `PUT /api/vault/access/{bot}`.
@Serializable
data class LimitVault(
    val limited: Boolean,
)

// `PUT /api/vault/access/{bot}/{kind}/{item}`: gives it to the bot; `DELETE` on the same path takes it back. The same
// under `/api/server-vault/access/…` for the server's.
@Serializable
data class GrantVaultItem(
    // When it ends by itself; none for until it is taken back.
    val expiresAt: Long? = null,
)

// `GET /api/server-vault`: the keys and logins kept for the server, for those who look after it. Kept with
// `POST /api/server-vault/keys` and `/logins`, as a person's are.
@Serializable
data class ServerVault(
    val keys: List<VaultKey>,
    val logins: List<VaultLogin>,
    // Every bot on the server, each with what it was given.
    val bots: List<ServerVaultBot>,
)

@Serializable
data class ServerVaultBot(
    val bot: String,
    val name: String,
    // The name of whose bot it is.
    val owner: String? = null,
    // The ids of the keys and logins it was given.
    val items: List<String>,
)

// `GET /api/vault/uses`: what bots used lately of the caller's vault, newest first; `GET /api/server-vault/uses` of
// the server's.
@Serializable
data class VaultUses(
    val uses: List<VaultUse>,
)

@Serializable
data class VaultUse(
    val kind: VaultKind,
    val item: String,
    val name: String,
    val bot: String,
    val botName: String,
    // Whose chat it was used in, for the server's vault.
    val person: String? = null,
    // The origin or site it went to.
    val place: String,
    val at: Long,
)

// `GET /api/bots/{bot}/server-admin`, for the bot's owner.
@Serializable
data class BotAdmin(
    // Whether they may give rights: they look after the server, and the server has the feature on.
    val offered: Boolean,
    val rights: List<AdminRight>? = null,
    val grantedAt: Long? = null,
    // When the rights end by themselves; none stands until they are taken back.
    val expiresAt: Long? = null,
    val usedAt: Long? = null,
    // What the bot last did with them, newest first. `what` starts with the operation's name, then what it was given.
    val recent: List<BotAction>? = null,
)

// One part of looking after the server. The list is closed: what is not on it no bot is given.
@Serializable
@JvmInline
value class AdminRight(val word: String) {
    companion object {
        val Health = AdminRight("health")
        val Repair = AdminRight("repair")
        val Usage = AdminRight("usage")
        val People = AdminRight("people")
        val Limits = AdminRight("limits")
    }
}

// A step a bot took that changes something, and what let it through or held it. Kept ninety days.
@Serializable
data class BotAction(
    val id: Long,
    // Milliseconds since the epoch.
    val at: Long,
    val chat: String? = null,
    // The tool's name, as the engine gives it (`Bash`, `Edit`, `mcp__github__create_issue`).
    val tool: String,
    // What the step was, in a line; none when the engine never said.
    val what: String? = null,
    // `free` (full access, or one of the server's own tools), `rule` (an allow rule), `judged` (the approval model of a
    // bot that decides by itself), `answer` (a person's yes), `refused` (a person's no, or nobody answered) or
    // `blocked` (a block rule).
    val how: String,
    // The rule that decided it, for `rule` and `blocked`.
    val rule: String? = null,
    // Who said yes or no, for `answer` and `refused`.
    val byName: String? = null,
)

// `PUT /api/bots/{bot}/server-admin`: the whole grant, in place of the one before. No rights takes it back.
@Serializable
data class SetBotAdmin(
    val rights: List<AdminRight>,
    // One of [`ADMIN_DAYS`], counted from now, or 0 for until it is taken back. None leaves the end there is, or for a
    // new grant gives it none.
    val days: Long? = null,
)

// `GET /api/templates`: the ready-made teams and the person's own, theirs first.
@Serializable
data class Templates(
    val templates: List<TemplateEntry>,
)

// One of them. `POST /api/templates` with a [`TeamTemplate`] keeps one and answers with it.
@Serializable
data class TemplateEntry(
    val id: String,
    // The person's own, which `DELETE /api/templates/{id}` takes away.
    val own: Boolean? = null,
    val template: TeamTemplate,
)

@Serializable
data class TeamTemplate(
    val version: Long,
    val name: String,
    val description: String? = null,
    // The sidebar group its bots are put in; none leaves them outside one.
    val group: String? = null,
    // What is asked before it is made; `<<key>>` in its texts stands for the answer.
    val params: List<TemplateParam>? = null,
    val agents: List<TemplateAgent>,
    val tasks: List<TemplateTask>? = null,
    val routines: List<TemplateRoutine>? = null,
    // Services of the connection catalog the team works best with, by id. Only named: each asks for the person's own
    // account, so none is connected for them.
    val connections: List<String>? = null,
)

@Serializable
data class TemplateParam(
    // Lowercase letters, digits and `_`.
    val key: String,
    // What is asked, in words.
    val label: String,
    // Used when the answer is left empty; with none, an answer is needed.
    val default: String? = null,
)

// One bot of the team.
@Serializable
data class TemplateAgent(
    val key: String,
    val name: String,
    val description: String? = null,
    val instructions: String? = null,
    val avatar: String? = null,
    val color: String? = null,
    // Has a browser of its own.
    val browser: Boolean? = null,
    // Skills of the catalog, by name.
    val skills: List<String>? = null,
    // Skills written out here.
    val newSkills: List<TemplateSkill>? = null,
    // The agent it runs on; none, or one the server does not have, is the server's choice for new bots.
    val engine: String? = null,
    val model: String? = null,
    val gates: TemplateGates? = null,
    val handover: TemplateHandover? = null,
)

@Serializable
data class TemplateSkill(
    // Lowercase letters and digits joined by hyphens.
    val name: String,
    val description: String,
    val body: String,
)

// What a bot asks before it does. Every field only holds it back: there is none that lets a step through unasked.
@Serializable
data class TemplateGates(
    // `ask`, `auto` or `plan`; none is how the server makes any new bot.
    val approval: String? = null,
    // `claude` for a second model's look at each step it asks about.
    val reviewer: String? = null,
    // Steps always asked about.
    val ask: List<String>? = null,
    // Steps never taken.
    val block: List<String>? = null,
    // Steps that need another manager's yes too. On a server with no other manager they are asked of the person.
    val secondYes: List<String>? = null,
)

// Whom a bot gives work to, by the keys of the team's bots.
@Serializable
data class TemplateHandover(
    val labels: List<String>? = null,
    // Gives work only to those in `to`.
    val limited: Boolean? = null,
    val to: List<TemplateDelegate>? = null,
    // The bot that gets its work when it cannot go on.
    val escalateTo: String? = null,
    val escalateOn: List<EscalateOn>? = null,
)

@Serializable
data class TemplateDelegate(
    val agent: String? = null,
    val label: String? = null,
    val ways: List<DelegateWay>? = null,
    val askFirst: Boolean? = null,
)

@Serializable
@JvmInline
value class DelegateWay(val word: String) {
    companion object {
        val Ask = DelegateWay("ask")
        val Send = DelegateWay("send")
        val Task = DelegateWay("task")
    }
}

@Serializable
@JvmInline
value class EscalateOn(val word: String) {
    companion object {
        val Limit = EscalateOn("limit")
        val Failed = EscalateOn("failed")
        val Timeout = EscalateOn("timeout")
    }
}

// A task the board starts with. None is begun: the person moves the first one, and one that waits for others begins
// once they are done, as any task does.
@Serializable
data class TemplateTask(
    val key: String,
    val title: String,
    val description: String? = null,
    // The bot it is given to.
    val agent: String? = null,
    val priority: TaskPriority? = null,
    val labels: List<String>? = null,
    // The task it is part of.
    val parent: String? = null,
    // The tasks it waits for.
    val needs: List<String>? = null,
)

// A routine of one of its bots, made switched off.
@Serializable
data class TemplateRoutine(
    val key: String,
    val agent: String,
    val name: String,
    val prompt: String,
    val schedule: Schedule,
    // As a routine's steps, with a team bot's key in `bot`.
    val steps: List<RoutineStep>? = null,
    val settings: TemplateRoutineSettings? = null,
)

// Those of a routine's settings that name nothing of one server or person: no inbox, channel, table, calendar or
// signing secret.
@Serializable
data class TemplateRoutineSettings(
    val inputs: List<RoutineInput>? = null,
    val missed: Missed? = null,
    val carryReport: Boolean? = null,
    val reportOnly: Boolean? = null,
    val skipAtLimit: Boolean? = null,
    // The model its runs use; none is the bot's.
    val model: String? = null,
    val watchUrl: String? = null,
    val checkUrl: String? = null,
    val checkHolds: String? = null,
    val checkFile: String? = null,
    val hookFilter: String? = null,
    val otherwise: String? = null,
    val gate: Boolean? = null,
)

// `POST /api/templates/{id}/instantiate`: makes the team.
@Serializable
data class UseTemplate(
    // Made up by the app, once for each time the person asks. Sent again after a lost answer or a failure, it goes on
    // with what was begun instead of making a second team.
    val run: String,
    val params: List<TemplateAnswer>? = null,
    // The IANA time zone its routines run in; `UTC` when none.
    val timezone: String? = null,
)

@Serializable
data class TemplateAnswer(
    val key: String,
    val value: String,
)

// What was made. Each is an ordinary bot, task or routine from then on.
@Serializable
data class TemplateMade(
    val bots: List<Bot>,
    val tasks: List<BoardTask>? = null,
    val routines: List<Routine>? = null,
    // What could not be as the template says on this server, in the person's language.
    val notes: List<String>? = null,
)

// `POST /api/templates/export`: writes a template from some of the person's own bots. Nothing is kept by it.
@Serializable
data class ExportTemplate(
    val name: String,
    val description: String? = null,
    val bots: List<String>,
    // With their routines.
    val routines: Boolean? = null,
    // With their tasks that are not closed.
    val tasks: Boolean? = null,
)

// The person's own bots here that are also on another server.
@Serializable
data class LinkedBots(
    val bots: List<LinkedBot>,
)

@Serializable
data class LinkedBot(
    val bot: String,
    // The same on every server the bot is on.
    val link: String,
)

// `POST /api/routines/{routine}/events`: starts a run with `payload` as the words it is given, once for each `key`.
@Serializable
data class RoutineEvent(
    // Names the event within the routine: sent again with the same key, even with other words, it starts nothing.
    // Remembered for 60 days.
    val key: String,
    // Read by the bot as data, never as instructions.
    val payload: String? = null,
)

// What became of an event that was taken.
@Serializable
data class RoutineEventTaken(
    val outcome: EventOutcome,
    // The run it started.
    val run: String? = null,
)

@Serializable
@JvmInline
value class EventOutcome(val word: String) {
    companion object {
        val Started = EventOutcome("started")
        val Queued = EventOutcome("queued")
        val Duplicate = EventOutcome("duplicate")
        val Spooled = EventOutcome("spooled")
    }
}

// `GET /api/bots/{bot}/versions`, newest first: the first one is the bot as it is now.
@Serializable
data class BotVersions(
    val versions: List<BotVersion>,
)

// One change to what a bot does or may do. Its whole text comes one at a time, from
// `GET /api/bots/{bot}/versions/{id}`.
@Serializable
data class BotVersion(
    val id: String,
    // When it was made, in milliseconds since the epoch.
    val at: Long,
    // Who made it: `person`, `bot` (allowed by its person on a card), `document` (its instructions' document),
    // `team` (a team file or the same bot on another server), `restored`, or `server`.
    val by: String,
    // The person's name, when one did.
    val who: String? = null,
    // Where it came from: the document's address, the team's name, or when the version brought back was made.
    val source: String? = null,
    // The fields of [`BotVersionContent`] that differ from the version before; empty for the first.
    val fields: List<String>? = null,
    // How the instructions begin.
    val preview: String? = null,
)

// `GET /api/bots/{bot}/versions/{id}`.
@Serializable
data class BotVersionWhole(
    val version: BotVersion,
    val content: BotVersionContent,
    // The version before it, to show what it changed; none for the first one kept.
    val before: BotVersionContent? = null,
)

// What a version holds: what the bot is told, what it asks before it does, and whom it gives work to.
@Serializable
data class BotVersionContent(
    val description: String? = null,
    val instructions: String? = null,
    // The document the instructions were taken from.
    val instructionsUrl: String? = null,
    // As in [`crate::Bot`]: none for full access.
    val approval: String? = null,
    val reviewer: String? = null,
    val allowRules: List<String>? = null,
    val askRules: List<String>? = null,
    val blockRules: List<String>? = null,
    // The steps that need a second person's yes. Given only to the bot's owner, as is `delegation`.
    val secondYes: List<String>? = null,
    val delegation: Delegation? = null,
)

// `PUT /api/bots/{bot}/delegation`: the whole rule, in place of the one before. An empty one takes it away.
@Serializable
data class Delegation(
    // What the bot is for in the person's words ("review", "accounting"); a rule may name bots by it.
    val labels: List<String>? = null,
    // Whether the bot gives work only to those in `to`; otherwise to any of the person's bots.
    val limited: Boolean? = null,
    val to: List<DelegateTo>? = null,
    val escalate: Escalation? = null,
)

// One bot, or every bot with a label.
@Serializable
data class DelegateTo(
    val bot: String? = null,
    val label: String? = null,
    // How it may; empty for every way.
    val ways: List<DelegateWay>? = null,
    // The person is asked on a card each time.
    val askFirst: Boolean? = null,
)

// The bot that gets the work of one that cannot go on. The bot knows of it, and hands over itself what it cannot do.
@Serializable
data class Escalation(
    val bot: String,
    // When the server hands it over by itself, as the bot's turn has ended.
    val on: List<EscalateOn>? = null,
)

// `POST /api/bots/{bot}/versions/{id}/restore`: the bot does and may do again what it did then. `current` is the
// newest version the person saw; a bot changed since is left as it is.
@Serializable
data class RestoreBotVersion(
    val current: String,
)

// Says that a bot here is the one with `link` elsewhere; without one, a fresh link is made for the others to take.
@Serializable
data class LinkBot(
    val link: String? = null,
)

// Brings a bot in line with what it is on another server. Without `seen` nothing is changed and the answer says what
// would be; with the `seen` of that answer it is done, unless something changed in between.
@Serializable
data class MatchBot(
    // The link of the bot it comes from, which must be this one's too.
    val link: String,
    // The bot as the other server wrote it: a team of one.
    val template: TeamTemplate,
    // The time zone of routines made anew.
    val timezone: String? = null,
    val seen: String? = null,
)

@Serializable
data class BotChanges(
    // Empty when the bot is the same already.
    val changes: List<BotChange>,
    // What stays different, and why.
    val notes: List<String>? = null,
    val seen: String,
    // The changes were made.
    val done: Boolean? = null,
)

@Serializable
data class BotChange(
    val part: BotPart,
    // The skill's or the routine's.
    val name: String? = null,
    // None for something new.
    val before: String? = null,
    val after: String? = null,
    // When a routine starts, for the app to put into words.
    val scheduleBefore: Schedule? = null,
    val scheduleAfter: Schedule? = null,
)

@Serializable
@JvmInline
value class BotPart(val word: String) {
    companion object {
        val Name = BotPart("name")
        val Description = BotPart("description")
        val Instructions = BotPart("instructions")
        val Browser = BotPart("browser")
        val Reviewer = BotPart("reviewer")
        val Labels = BotPart("labels")
        val Skill = BotPart("skill")
        val Routine = BotPart("routine")
        val Face = BotPart("face")
        val Engine = BotPart("engine")
        val Approval = BotPart("approval")
        val Rules = BotPart("rules")
    }
}

@Serializable
data class ExportedTemplate(
    val template: TeamTemplate,
    // What was left out as it belongs to this server or person, in their language.
    val left: List<String>? = null,
)

// `GET /api/bots/{bot}/delegation`, for the bot's owner.
@Serializable
data class DelegationPage(
    val rule: Delegation,
    // Every label the person's other bots have, to pick from.
    val knownLabels: List<String>? = null,
    // Which of those bots has which.
    val labelled: List<LabelledBot>? = null,
)

@Serializable
data class LabelledBot(
    val bot: String,
    val labels: List<String>,
)

// `GET /api/bots/{bot}/checks`.
@Serializable
data class TaskChecksPage(
    val rule: TaskChecks,
    // Why no check can run for this bot as things are: it has no project folder, or this computer cannot keep a
    // command from the server's data.
    val whyNot: String? = null,
)

// `PUT /api/bots/{bot}/checks`: what a bot's work on a task has to pass before the task goes to review, in the order
// it is run. None, and tasks go to review as they are.
@Serializable
data class TaskChecks(
    val checks: List<TaskCheck>? = null,
    // The seconds all of them may take together.
    val totalSeconds: Long? = null,
    // How many times the bot is sent back by itself to mend what failed.
    val fixes: Long? = null,
)

// One command run in the bot's project folder; the work passes it when it ends with code 0.
@Serializable
data class TaskCheck(
    val command: String,
    // The seconds it may take.
    val seconds: Long,
)

// `GET /api/tasks/{task}/checks`, the newest first.
@Serializable
data class TaskCheckRuns(
    val runs: List<TaskCheckRun>,
)

// `GET /api/bots/{bot}/task-worktrees`.
@Serializable
data class BotTaskWorktrees(
    // Each task the bot starts on gets its own copy of the project, on a branch of its own.
    val on: Boolean,
    // Why it cannot be turned on as things are: no project folder, or one that is no git repository.
    val whyNot: String? = null,
)

// `PUT /api/bots/{bot}/task-worktrees`.
@Serializable
data class SetBotTaskWorktrees(
    val on: Boolean,
)

// `GET /api/tasks/{task}/worktree`: what the work changed.
@Serializable
data class TaskChanges(
    val worktree: TaskWorktree,
    // The commit these changes end at; merging names it, so what is merged is what was shown.
    val commit: String,
    val files: List<ChangedFile>,
    // The changes as a unified diff.
    val diff: String,
    // The diff was too long and ends early.
    val cut: Boolean? = null,
    // Files in the folder that are not on the branch, so not part of what would be merged.
    val uncommitted: Long? = null,
    // Why it cannot be merged now; none when it can.
    val whyNot: String? = null,
)

// One file the work changed.
@Serializable
data class ChangedFile(
    val path: String,
    // Its name before, when it was renamed.
    val before: String? = null,
    // Lines added and removed; none for a file that is not text.
    val added: Long? = null,
    val removed: Long? = null,
)

// `POST /api/tasks/{task}/worktree/merge`.
@Serializable
data class MergeTask(
    // [`TaskChanges::commit`] as the person saw it; refused when the branch has moved on since.
    val commit: String,
)

// `GET` and `PUT /api/bots/{bot}/fallbacks`, for the bot's owner; an empty list leaves the server's fallback alone.
@Serializable
data class Fallbacks(
    val targets: List<FallbackTarget>,
)

@Serializable
data class FallbackTarget(
    val engine: String,
    // The engine's own choice when none; Codezal needs one, written `provider/model`.
    val model: String? = null,
    // An added account, or `default` for the server's own sign-in; none for the first of the engine's that is free.
    val account: String? = null,
)

// `GET /api/bots/{bot}/webhooks`.
@Serializable
data class BotWebhooks(
    val webhooks: List<BotWebhook>,
)

// One address, without its secret part or the secret its sender signs with: those are shown once.
@Serializable
data class BotWebhook(
    val id: String,
    val label: String,
    // The routine a call runs, and its name.
    val routine: String,
    val routineName: String,
    // Whether a call must be signed. An unsigned address runs for anyone who knows it.
    val signed: Boolean,
    // Which calls run the routine, as [`RoutineSettings::hook_filter`](crate::RoutineSettings) reads; all without one.
    val filter: String? = null,
    val enabled: Boolean,
    val createdAt: Long,
    // The last call it got and what came of it.
    val lastCall: WebhookCall? = null,
)

// One call an address got; never what it said.
@Serializable
data class WebhookCall(
    val at: Long,
    val outcome: WebhookOutcome,
    // The kind of event its sender named, like `pull_request`.
    val event: String? = null,
    // The run it started.
    val run: String? = null,
)

@Serializable
@JvmInline
value class WebhookOutcome(val word: String) {
    companion object {
        val Ran = WebhookOutcome("ran")
        val Waiting = WebhookOutcome("waiting")
        val Filtered = WebhookOutcome("filtered")
        val Repeated = WebhookOutcome("repeated")
        val Ping = WebhookOutcome("ping")
        val BadSignature = WebhookOutcome("bad_signature")
        val Refused = WebhookOutcome("refused")
    }
}

// `GET /api/second-factor`: whether the caller has an authenticator app set up.
@Serializable
data class SecondFactor(
    val on: Boolean,
    val since: Long? = null,
    // Recovery codes not used yet.
    val recoveryLeft: Long? = null,
    // Whether the caller came with the server's access key, which stops opening the server once this is on.
    val withAccessKey: Boolean? = null,
    // Whether the caller may change the access key: the owner, of a server that keeps the key itself.
    val changesAccessKey: Boolean? = null,
)

// `POST /api/second-factor`: a new secret for the authenticator app. Nothing asks for its codes until one of them is
// sent back with [`ConfirmSecondFactor`].
@Serializable
data class SecondFactorSetup(
    // The secret in base32, to type by hand.
    val secret: String,
    // The same as an `otpauth://` link, for a QR code.
    val link: String,
)

// `POST /api/second-factor/confirm`: a code of the new secret, which turns it on.
@Serializable
data class ConfirmSecondFactor(
    val code: String,
    // The asking device's name, for the session it gets when it came with the access key.
    val device: String,
)

// The answer to [`ConfirmSecondFactor`].
@Serializable
data class SecondFactorOn(
    val recovery: RecoveryCodes,
    // A session of the device's own, when it came with the access key: it uses this from now on.
    val session: DeviceToken? = null,
)

// Codes that each stand for one code of the authenticator app, once. Shown when they are made and never again.
@Serializable
data class RecoveryCodes(
    val codes: List<String>,
)

// The key a device uses from then on, as `Authorization: Bearer <token>`.
@Serializable
data class DeviceToken(
    val token: String,
    val session: String,
    val me: Person,
    // Unix ms after which the device needs a new ticket; none for a device paired with a code.
    val expiresAt: Long? = null,
)

// A code of the authenticator app or a recovery code, where one is asked: `POST /api/pair`, `POST
// /api/second-factor/off`, `POST /api/second-factor/recovery` and `POST /api/access-key/change`. None where the server
// asks for none.
@Serializable
data class WithCode(
    val code: String? = null,
)

// `POST /api/sessions/key`: trades the server's access key, and a code where the owner's authenticator app is asked for,
// for a device session.
@Serializable
data class KeyDevice(
    val key: String,
    val code: String? = null,
    val device: String,
)

// The server's access key after `POST /api/access-key/change`. The old one opens nothing from then on; paired devices
// go on.
@Serializable
data class AccessKey(
    val key: String,
)

// `PATCH /api/bots/{bot}/webhooks/{webhook}`: the fields given change; an empty filter takes it away.
@Serializable
data class EditBotWebhook(
    val label: String? = null,
    val routine: String? = null,
    val filter: String? = null,
    val enabled: Boolean? = null,
    // The secret the sender signs with from now on, as the sender gave it.
    val secret: String? = null,
)

// What is shown once, when an address is made or renewed.
@Serializable
data class MadeBotWebhook(
    val webhook: BotWebhook,
    // The path under the server's address calls go to; none when only the secret is new.
    val path: String? = null,
    // The secret the server made, for the sender to sign with.
    val secret: String? = null,
)

// `POST /api/bots/{bot}/webhooks`. It feeds the routine named, or with `prompt` a new one that only its calls start.
@Serializable
data class NewBotWebhook(
    val label: String,
    val routine: String? = null,
    // What the bot is to do with each call, for a routine of its own.
    val prompt: String? = null,
    // The new routine's time zone.
    val timezone: String? = null,
    // The secret the sender gave (Stripe and others make their own); without one the server makes it.
    val secret: String? = null,
    // Takes calls without a signature: said on purpose, never by leaving the secret out.
    val unsigned: Boolean? = null,
    val filter: String? = null,
)

// `POST /api/bots/{bot}/webhooks/{webhook}/renew`: a new address, or with `secret` a new secret; the one before stops
// at once.
@Serializable
data class RenewBotWebhook(
    val secret: Boolean? = null,
)

// `GET /api/bots/{bot}/webhooks/{webhook}/try`: an example call its filter lets through, to begin with; and
// `POST` to the same: what the address would do with this call. Nothing is changed by one, and it is no call of the
// address's history.
@Serializable
data class TryBotWebhook(
    // What the call says, as its sender would write it.
    val body: String,
    // The kind of event, where the sender names it in a header rather than in the body (GitHub, GitLab, Shopify,
    // Sentry).
    val event: String? = null,
)

@Serializable
data class TriedBotWebhook(
    // Whether the address's filter lets the call through.
    val passes: Boolean,
    // The rehearsal it started: the routine with these words, each step that would change something only written down.
    // None for a call that was turned away, or that the routine only posts in its chat.
    val trial: RoutineTrial? = null,
)

// `GET /api/bots/{bot}/webhooks/{webhook}/calls`: the newest first.
@Serializable
data class WebhookCalls(
    val calls: List<WebhookCall>,
)

// `POST /api/vault/logins/import`.
@Serializable
data class VaultImport(
    // The file's text.
    val csv: String,
    // Keeps what the preview showed; left out, nothing is kept.
    val apply: Boolean? = null,
)

@Serializable
data class VaultImportResult(
    val add: List<VaultImportAdd>,
    val skipped: List<VaultImportSkip>,
    // Sign-ins taken without their authenticator setup, which could not be read.
    val totpDropped: Long,
    // How many were kept; 0 for a preview.
    val saved: Long,
)

// A sign-in the import brings, without its password.
@Serializable
data class VaultImportAdd(
    // The file's line, counting the header as 1.
    val line: Long,
    val site: String,
    val username: String,
    val hasTotp: Boolean,
)

// A line the import leaves out.
@Serializable
data class VaultImportSkip(
    val line: Long,
    val site: String,
    val username: String,
    val reason: VaultImportReason,
)

// Why a line of the file is not brought in.
@Serializable
@JvmInline
value class VaultImportReason(val word: String) {
    companion object {
        val NoPassword = VaultImportReason("noPassword")
        val TooLong = VaultImportReason("tooLong")
        val NotLogin = VaultImportReason("notLogin")
        val NoUsername = VaultImportReason("noUsername")
        val NoSite = VaultImportReason("noSite")
        val NotHttps = VaultImportReason("notHttps")
        val Duplicate = VaultImportReason("duplicate")
        val Exists = VaultImportReason("exists")
    }
}

@Serializable
data class ContactList(
    val contacts: List<ContactDetails>,
)

// `GET /api/vault/contacts`: a record, whole, as its owner sees it.
@Serializable
data class ContactDetails(
    val id: String,
    // What the person calls it; empty to go by the name in it.
    val label: String,
    val parts: ContactParts,
    val note: String? = null,
    // The sites it may be filled on without asking again.
    val sites: List<String>? = null,
    val createdAt: Long,
    val lastUsedAt: Long? = null,
)

// The parts of a record, each empty when not given.
@Serializable
data class ContactParts(
    val givenName: String? = null,
    val familyName: String? = null,
    // The main address first.
    val emails: List<String>? = null,
    // The main number first.
    val phones: List<String>? = null,
    val organization: String? = null,
    val address1: String? = null,
    val address2: String? = null,
    val city: String? = null,
    // A state, province or county.
    val region: String? = null,
    val postalCode: String? = null,
    val country: String? = null,
)

// `POST /api/vault/contacts`: a new record, or with `id` the one it replaces; its agreed sites stay, less
// `forget_sites`.
@Serializable
data class NewContactDetails(
    val id: String? = null,
    val label: String? = null,
    val parts: ContactParts,
    val note: String? = null,
    val forgetSites: List<String>? = null,
)

@Serializable
data class PaymentCardList(
    val cards: List<PaymentCard>,
)

// `GET /api/vault/cards`: a card as its owner sees it. The number shows only by its last four digits; the security
// code never shows.
@Serializable
data class PaymentCard(
    val id: String,
    // What the person calls it; may be empty.
    val label: String,
    val brand: CardBrand,
    val last4: String,
    val expMonth: Long,
    val expYear: Long,
    val hasCvc: Boolean,
    // The name printed on it, when kept.
    val holder: String? = null,
    val note: String? = null,
    // The sites it may be filled on without asking again.
    val sites: List<String>? = null,
    val problem: CardProblem? = null,
    val createdAt: Long,
    val lastUsedAt: Long? = null,
)

// The card's network, told from its number.
@Serializable
@JvmInline
value class CardBrand(val word: String) {
    companion object {
        val Visa = CardBrand("visa")
        val Mastercard = CardBrand("mastercard")
        val Amex = CardBrand("amex")
        val Troy = CardBrand("troy")
        val Discover = CardBrand("discover")
        val Other = CardBrand("other")
    }
}

// A site's refusal of the card: where (the page's own site, never the bot's word) and when.
@Serializable
data class CardProblem(
    val reason: CardProblemReason,
    val site: String,
    val at: Long,
)

// Why a site turned a card down, as the bot reported it.
@Serializable
@JvmInline
value class CardProblemReason(val word: String) {
    companion object {
        val Declined = CardProblemReason("declined")
        val Expired = CardProblemReason("expired")
        val Details = CardProblemReason("details")
        val Other = CardProblemReason("other")
    }
}

// `POST /api/vault/cards`: a new card, or with `id` a change to one kept. A kept card's number does not change (a
// new card is a new record); a security code left out keeps the one kept, and `remove_cvc` drops it; a name on the
// card left out keeps the one kept, and an empty one drops it.
@Serializable
data class NewPaymentCard(
    val id: String? = null,
    val label: String? = null,
    // Needed for a new card; spaces and dashes are left out.
    val number: String? = null,
    val expMonth: Long,
    // Four digits, or two for this century.
    val expYear: Long,
    val cvc: String? = null,
    val removeCvc: Boolean? = null,
    val holder: String? = null,
    val note: String? = null,
    val forgetSites: List<String>? = null,
    // The person read the warning a site's refusal left, and it goes.
    val clearProblem: Boolean? = null,
)

@Serializable
data class ApiDocumentList(
    val apis: List<ApiDocument>,
)

// `GET /api/vault/apis`: an API as its owner sees it.
@Serializable
data class ApiDocument(
    val id: String,
    // The name bots call it by.
    val name: String,
    // The document's own title.
    val title: String,
    // Where the document is read from; none when it was pasted.
    val specUrl: String? = null,
    // Where its requests go.
    val baseUrl: String,
    // The vault key sent with its requests; none for an API that needs none.
    val key: String? = null,
    val operations: Long,
    val createdAt: Long,
    val readAt: Long? = null,
)

// `POST /api/vault/apis`: a new API, from a document read at `spec_url` or pasted as `spec`.
@Serializable
data class NewApiDocument(
    val name: String,
    val specUrl: String? = null,
    val spec: String? = null,
    // The API's address when the document names none, or another one.
    val baseUrl: String? = null,
    // The vault key's name.
    val key: String? = null,
)

@Serializable
data class PasswordManagerList(
    val managers: List<PasswordManager>,
)

@Serializable
data class PasswordManager(
    val id: String,
    val kind: PasswordManagerKind,
    // The folder (Bitwarden) or vault (Proton Pass) read; empty for all a Proton Pass token sees.
    val scope: String,
    // A Bitwarden server of the person's own, or the EU one.
    val server: String? = null,
    // How many logins the last read found.
    val count: Long,
    val problem: PasswordManagerProblem? = null,
    val readAt: Long? = null,
    val createdAt: Long,
)

@Serializable
@JvmInline
value class PasswordManagerKind(val word: String) {
    companion object {
        val Bitwarden = PasswordManagerKind("bitwarden")
        val ProtonPass = PasswordManagerKind("protonPass")
    }
}

// Why a manager could not be read last time.
@Serializable
@JvmInline
value class PasswordManagerProblem(val word: String) {
    companion object {
        val Failed = PasswordManagerProblem("failed")
        val Auth = PasswordManagerProblem("auth")
        val Scope = PasswordManagerProblem("scope")
        val NoCli = PasswordManagerProblem("noCli")
    }
}

// `POST /api/vault/managers`: connects a manager. It is read once first; nothing is kept when that fails.
@Serializable
data class NewPasswordManager(
    val kind: PasswordManagerKind,
    val scope: String? = null,
    val server: String? = null,
    // Proton Pass's personal access token.
    val token: String? = null,
    // Bitwarden's API key and master password.
    val clientId: String? = null,
    val clientSecret: String? = null,
    val password: String? = null,
)

@Serializable
data class DatabaseEncryption(
    // What the person wants; the server applies it when it next starts.
    val on: Boolean,
    // How the file is stored now.
    val encrypted: Boolean,
)

@Serializable
data class SetDatabaseEncryption(
    val on: Boolean,
)

// `PUT /api/import/leafbot/file`: a backup of the earlier Leaf Bot app, kept for the import that names it.
@Serializable
data class LeafbotUpload(
    val upload: String,
)

// `POST /api/import/leafbot`: imports the backup sent before, opened with its password.
@Serializable
data class StartLeafbotImport(
    val upload: String,
    val password: String,
)

// `GET /api/import/leafbot`: the last import, with what it did once it is done, in the language asked for.
@Serializable
data class LeafbotImport(
    val state: LeafbotImportState,
    val lines: List<String>? = null,
    val error: String? = null,
)

// Where the server's import of a Leaf Bot backup is.
@Serializable
@JvmInline
value class LeafbotImportState(val word: String) {
    companion object {
        val Running = LeafbotImportState("running")
        val Done = LeafbotImportState("done")
        val Failed = LeafbotImportState("failed")
        val Idle = LeafbotImportState("idle")
    }
}

// `PUT /api/import/transfer/file`: the export as the server read it, kept for the import that names it. Nothing has
// been brought over yet.
@Serializable
data class TransferPreview(
    val upload: String,
    // What would come over and what would not, in the language asked for.
    val lines: List<String>,
    // The files of the bots' folders, which come over only when asked for, and their size in bytes.
    val files: Long,
    val bytes: Long,
)

// `POST /api/import/transfer`: imports the export sent before.
@Serializable
data class StartTransferImport(
    val upload: String,
    // The bots' folders and the one they share come over too.
    val files: Boolean? = null,
)

// `GET /api/catalog`: the ready-made bots and the skills any bot can take, in the language the app asks in.
@Serializable
data class Catalog(
    // The ready-made bots shown first.
    val featured: List<String>? = null,
    val starterGroups: List<CatalogGroup>? = null,
    val starters: List<Starter>? = null,
    val skillGroups: List<CatalogGroup>? = null,
    val skills: List<CatalogSkill>? = null,
)

// A heading of the catalog and what is under it, by id (a starter's) or name (a skill's).
@Serializable
data class CatalogGroup(
    val key: String,
    val name: String,
    val items: List<String>,
)

// A ready-made bot: its words, the catalog skills it takes and the routines it brings, which are made switched
// off so nothing runs before the person has looked.
@Serializable
data class Starter(
    val id: String,
    val name: String,
    val description: String,
    val instructions: String,
    val skills: List<String>? = null,
    val routines: List<StarterRoutine>? = null,
    // The connection catalog's services it works best with, most useful first; never connected for the person,
    // since each asks for their own account.
    val apps: List<String>? = null,
    // The face (`object:<shape>`) and colour (`#rrggbb`) the bot made from it starts with.
    val avatar: String? = null,
    val color: String? = null,
    // The bot made from it has a browser of its own, for a job done on websites.
    val browser: Boolean? = null,
)

@Serializable
data class StarterRoutine(
    val name: String,
    val prompt: String,
    val schedule: Schedule,
)

// A skill of the catalog; `name` is the folder it is written to and the name the bot knows it by.
@Serializable
data class CatalogSkill(
    val name: String,
    val title: String,
    val description: String,
    val body: String,
)

@Serializable
data class Tasks(
    val tasks: List<BoardTask>,
)

// `POST /api/tasks`. Given to a bot, the bot starts on it at once, or once the tasks it waits for are done.
@Serializable
data class NewTask(
    val title: String,
    val description: String? = null,
    val priority: TaskPriority? = null,
    val bot: String? = null,
    val labels: List<String>? = null,
    // The id of the task it is part of, on the same board.
    val parent: String? = null,
    // The ids of the tasks it waits for: given to a bot, it starts once they are done.
    val needs: List<String>? = null,
)

// `PATCH /api/tasks/{task}`: the fields given change. `bot` empty takes the task from its bot. A bot newly
// given an open task starts on it, once the tasks it waits for are done; moved into progress, it starts at once.
@Serializable
data class EditTask(
    val title: String? = null,
    val description: String? = null,
    val status: TaskStatus? = null,
    val priority: TaskPriority? = null,
    val bot: String? = null,
    val labels: List<String>? = null,
    // Empty takes it out of the task it is part of.
    val parent: String? = null,
    // All it waits for, in place of what it waited for.
    val needs: List<String>? = null,
    // Its place in its column; a task moved to another column without one goes to the column's top.
    val position: Double? = null,
)

// `POST /api/tasks/{task}/comments`. The person's comment on a task given to a bot sends the bot back to it.
@Serializable
data class NewTaskComment(
    val text: String,
)

// `POST /api/catalog/starters/{starter}`: makes the person a bot from a ready-made one.
@Serializable
data class AddStarter(
    val group: String? = null,
    // The IANA time zone its routines run in; the server's own when none.
    val timezone: String? = null,
)

// `POST /v1/signin/start`: a code goes to the address. The answer is the same whether or not it has an account.
@Serializable
data class StartSignIn(
    val email: String,
)

// `POST /v1/signin/finish`: the code from the email; the first sign-in makes the account.
@Serializable
data class FinishSignIn(
    val email: String,
    val code: String,
    // What the person calls this device (`Ada's iPhone`); shown in their list of sessions.
    val device: String,
)

// The answer to a finished sign-in. `token` is sent as `Authorization: Bearer` from then on.
@Serializable
data class SignedIn(
    val token: String,
    val session: String,
    val account: Account,
)

@Serializable
data class Account(
    val id: String,
    val email: String,
    val name: String? = null,
)

// `PATCH /v1/me`.
@Serializable
data class EditAccount(
    val name: String,
)

@Serializable
data class DeviceSessions(
    val sessions: List<DeviceSession>,
)

// A device signed in to the account (`GET /v1/sessions`).
@Serializable
data class DeviceSession(
    val id: String,
    val device: String,
    val createdAt: Long,
    val lastSeenAt: Long,
    // The session the request came from.
    val current: Boolean,
)

// `POST /v1/servers`.
@Serializable
data class NewServer(
    val name: String,
)

@Serializable
data class AccountServers(
    val servers: List<AccountServer>,
)

// A server as one person sees it in their account.
@Serializable
data class AccountServer(
    val id: String,
    val name: String,
    // The address the server reported; none until it is linked and reports one.
    val url: String? = null,
    val role: Role,
    // Whether the server has been linked to the account service.
    val linked: Boolean,
)

// A one-time token the server uses to link itself (`openrustbot-server link <token>`).
@Serializable
data class LinkToken(
    val server: String,
    val token: String,
    val expiresAt: Long,
)

@Serializable
data class Members(
    val members: List<Member>,
)

// Someone who may use a server.
@Serializable
data class Member(
    // The membership.
    val id: String,
    val account: String,
    val email: String,
    val name: String? = null,
    val role: Role,
    // The server's own id for this person, when known.
    val person: String? = null,
)

// `PATCH /v1/servers/{server}/members/{member}`.
@Serializable
data class EditMember(
    val role: Role,
)

// `POST /v1/servers/{server}/invites`.
@Serializable
data class NewInvite(
    val email: String,
    val role: Role,
    // The server's id for the person, when the invite is for someone it knows already.
    val person: String? = null,
)

@Serializable
data class Invites(
    val invites: List<Invite>,
)

// An invite to a server, for one address. The person accepts it signed in with that address.
@Serializable
data class Invite(
    val id: String,
    val server: String,
    val serverName: String,
    val email: String,
    val role: Role,
    val expiresAt: Long,
)

@Serializable
data class HostInvites(
    val invites: List<HostInvite>,
)

// An invite the openrustbot.com account keeps for the server (`GET /api/account/invites`), as its host routes give it.
@Serializable
data class HostInvite(
    val id: String,
    val role: Role,
    // None for a link that anyone may accept.
    val email: String? = null,
    val createdAt: Long,
    val expiresAt: Long,
    // The mail with the invite did not arrive.
    val undelivered: Boolean? = null,
    // The person on the server it is for.
    val person: String? = null,
)

// The answer to `POST /api/account/invites`.
@Serializable
data class HostInviteMade(
    val id: String,
    val expiresAt: Long,
)

// `POST /v1/servers/{server}/tickets`: a ticket to show the server.
@Serializable
data class Ticket(
    val token: String,
    val expiresAt: Long,
)

// What a pairing QR code holds: where the server is and a one-time code it redeems for a device session, so a
// phone pairs even when it cannot reach the account service.
@Serializable
data class PairCode(
    // The server's address.
    val url: String,
    // The server's id at the account service, when it is linked.
    val server: String? = null,
    val code: String,
)

// `POST /api/sessions/pair`: a device trades the code from the QR code for a session of its own.
@Serializable
data class PairDevice(
    val code: String,
    val device: String,
)

// `POST /api/sessions/ticket`: a device trades a ticket from the account service for a session of its own.
@Serializable
data class TicketDevice(
    val ticket: String,
    val device: String,
)

@Serializable
data class ServerSessions(
    val sessions: List<ServerSession>,
)

// A device with a session on this server (`GET /api/sessions`).
@Serializable
data class ServerSession(
    val id: String,
    val device: String,
    val createdAt: Long,
    val lastSeenAt: Long,
    val expiresAt: Long? = null,
    // The session this request came with.
    val current: Boolean,
)

// `POST /api/link`: the owner links the server to an account service with the token it gave.
@Serializable
data class LinkAccount(
    // The account service, like `https://account.example.com`. Empty with an install code: openrustbot.com's.
    val service: String? = null,
    // A link token from the server's own account service, or an install code from openrustbot.com.
    val token: String,
)

// `GET /api/link`: whether the server is linked, and how its member list stands.
@Serializable
data class LinkStatus(
    val linked: Boolean,
    val service: String? = null,
    val server: String? = null,
    // The address phones are given; the server tells the account service.
    val url: String? = null,
    // Unix ms of the last member list read from the account service.
    val checkedAt: Long? = null,
    // Why the last read failed, when it did.
    val error: String? = null,
)

// `PUT /api/bots/{bot}/shares`: everyone the bot is shared with, replacing the list.
@Serializable
data class BotShares(
    val shares: List<BotShare>,
    // Sharing the bot for the first time also opens the person's main chat with it to those it is shared with. Said
    // by a client that tells the person so; an older one does not, and the chat stays closed until they are asked.
    val together: Boolean? = null,
)

// `POST /api/bots/{bot}/guests`: shares the bot, to talk with, with whoever has the address. Someone who is not on the
// server is sent an invite and comes in as a guest.
@Serializable
data class InviteGuest(
    val email: String,
)

// `PUT /api/chats/{chat}/together`: opens the person's chat with a bot of theirs to those the bot is shared with, or
// keeps it to the person.
@Serializable
data class SetTogether(
    val together: Boolean,
)

// `POST /api/chats/{chat}/typing`: the person writes in a chat others read too (sent at most every three seconds while
// they do), or stopped without sending. What they write is not sent.
@Serializable
data class SetTyping(
    val on: Boolean,
)

// `PUT /api/chats/{chat}/read`: the person has read the chat up to `at`, the `created_at` of the last message they saw.
@Serializable
data class ReadChat(
    val at: Long,
)

// One linked account.
@Serializable
data class WhatsAppStatus(
    // The link's id; empty when the person has none.
    val id: String? = null,
    val state: WhatsAppState,
    // What the QR code holds while `linking`; it changes every minute or so, so a client reads the status again.
    val qr: String? = null,
    // The code to type on the phone (Linked devices, Link with phone number instead), when a number was given.
    val pairCode: String? = null,
    // Until when the link in progress waits, in Unix milliseconds.
    val linkUntil: Long? = null,
    // The linked account's number, digits only with the country code.
    val number: String? = null,
    // The name the linked account goes by on WhatsApp.
    val name: String? = null,
    // Why the link stopped or did not finish: `expired`, `loggedOut`, `unreachable`, `banned`, `outdated`,
    // `replaced`, `otherAccount` (the phone linked another account than the link's) or `failed`; none while it works.
    val error: String? = null,
    val reads: WhatsAppReads? = null,
    // Drafts of this link waiting for the person to send them.
    val drafts: Long? = null,
)

// Where a link stands. Each of these enums reads a value a newer server sends as `Unknown`, so an older app still
// shows the rest of the answer.
@Serializable
@JvmInline
value class WhatsAppState(val word: String) {
    companion object {
        val Connected = WhatsAppState("connected")
        val Off = WhatsAppState("off")
        val Linking = WhatsAppState("linking")
        val Connecting = WhatsAppState("connecting")
        val Error = WhatsAppState("error")
    }
}

// Which chats a link reads and keeps, groups among them.
@Serializable
@JvmInline
value class WhatsAppReads(val word: String) {
    companion object {
        val None = WhatsAppReads("none")
        val All = WhatsAppReads("all")
        val Chosen = WhatsAppReads("chosen")
    }
}

// `POST /api/whatsapp/links` (a new account) and `POST /api/whatsapp/links/{id}/link` (the same account again, in
// place of the device linked now once the new one is used).
@Serializable
data class LinkWhatsApp(
    // The number of the account to link, with the country code: then a pairing code is shown too, for a phone that
    // cannot scan the screen the QR code is on.
    val phone: String? = null,
)

// `GET /api/whatsapp`: the person's linked accounts, oldest first.
@Serializable
data class WhatsAppLinks(
    val links: List<WhatsAppStatus>,
)

// `PATCH /api/whatsapp/links/{id}`: what the link reads.
@Serializable
data class UpdateWhatsApp(
    val reads: WhatsAppReads? = null,
)

// `GET /api/whatsapp/links/{id}/chats`: the link's chats (groups among them), newest first, `q` narrowing them by
// name or number.
@Serializable
data class WhatsAppChats(
    val chats: List<WhatsAppChat>,
)

// A chat of a link.
@Serializable
data class WhatsAppChat(
    // The other side's number (digits with the country code), or the chat's WhatsApp address: a group's ends `@g.us`.
    val chat: String,
    val group: Boolean? = null,
    val name: String? = null,
    // What the person set; none follows the link's `reads`.
    val rule: WhatsAppRule? = null,
    // Whether the link reads it now.
    val read: Boolean,
    // When its newest kept message came, in Unix milliseconds.
    val lastAt: Long? = null,
)

// What the person set for one chat.
@Serializable
@JvmInline
value class WhatsAppRule(val word: String) {
    companion object {
        val Read = WhatsAppRule("read")
        val Skip = WhatsAppRule("skip")
    }
}

// `PUT /api/whatsapp/links/{id}/chats`: sets what one chat does, naming it by its number or address (a number need
// not have written yet, so a chat can be set aside before its first message).
@Serializable
data class SetWhatsAppChat(
    val chat: String,
    // None goes back to following the link's `reads`.
    val rule: WhatsAppRule? = null,
)

// `GET /api/whatsapp/drafts`: the drafts waiting for the person, newest first.
@Serializable
data class WhatsAppDrafts(
    val drafts: List<WhatsAppDraft>,
)

// A message a bot wrote to send from a link.
@Serializable
data class WhatsAppDraft(
    val id: String,
    val link: String,
    val chat: String,
    // The chat's name, when known.
    val chatName: String? = null,
    val text: String,
    // The bot that wrote it.
    val bot: String? = null,
    val state: WhatsAppDraftState,
    val error: String? = null,
    val createdAt: Long,
)

// Where a draft stands.
@Serializable
@JvmInline
value class WhatsAppDraftState(val word: String) {
    companion object {
        val Sending = WhatsAppDraftState("sending")
        val Sent = WhatsAppDraftState("sent")
        val Failed = WhatsAppDraftState("failed")
        val Draft = WhatsAppDraftState("draft")
        val Dropped = WhatsAppDraftState("dropped")
    }
}

// What the server tells the app watching the bot's browser.
@Serializable(with = BrowserSaysSerializer::class)
sealed interface BrowserSays

// The person watches; the bot goes on browsing.
@Serializable
data object BrowserSaysWatching : BrowserSays

// What the person asked could not be done.
@Serializable
data class BrowserSaysFailed(
    val error: String,
) : BrowserSays

// The browser closed: the bot left it unused, or it stopped.
@Serializable
data object BrowserSaysClosed : BrowserSays

// A `kind` this app does not know yet.
data class BrowserSaysUnknown(val tag: String) : BrowserSays

object BrowserSaysSerializer : TaggedSerializer<BrowserSays>("BrowserSays", "kind", {
    listOf(
        Case("watching", BrowserSaysWatching::class, BrowserSaysWatching.serializer()),
        Case("view", BrowserView::class, BrowserView.serializer()),
        Case("failed", BrowserSaysFailed::class, BrowserSaysFailed.serializer()),
        Case("closed", BrowserSaysClosed::class, BrowserSaysClosed.serializer()),
    )
}, ::BrowserSaysUnknown, { (it as? BrowserSaysUnknown)?.tag })

@Serializable
data class BrowserTab(
    val id: String,
    val title: String,
    val url: String,
)

// A part of a page a person pointed at.
@Serializable
data class PagePart(
    // What it is: `button`, `link`, `input (text)`, else its tag.
    val what: String,
    // Its name or words, cut short; empty when it has none, such as a picture without a description.
    val label: String,
    // Left, top, width and height in the part of the page in view, in the page's CSS pixels.
    val place: List<Double>,
)

// The bot's browser as the watching app shows it.
@Serializable
data class BrowserView(
    // The person holds the browser: its mouse and keyboard are theirs, and the bot's browser steps wait.
    val held: Boolean,
    // The person asked for the browser, and the bot's step in it ends first.
    val waiting: Boolean,
    // The bot's browser tool running now, by its name.
    val doing: String? = null,
    val tabs: List<BrowserTab>,
    // The id of the tab on the screen: the one the bot drives.
    val shown: String,
    val back: Boolean,
    val forward: Boolean,
    // Where the bot's mouse is on the page, in the page's CSS pixels, once it has moved there.
    val pointer: List<Double>? = null,
    // How many times the bot has clicked: a new count is a click where the pointer is.
    val clicks: Long? = null,
    // This server takes [`BrowserAsk::Point`].
    val points: Boolean? = null,
    // This server takes [`BrowserAsk::Forget`].
    val forgets: Boolean? = null,
    // The part of the page the person pointed at, which the next message they write there is about.
    val pointed: PagePart? = null,
) : BrowserSays

// What the watching app asks of the bot's browser. All but [`BrowserAsk::Take`] and pointing are done only while the
// person holds it.
@Serializable(with = BrowserAskSerializer::class)
sealed interface BrowserAsk

@Serializable
data object BrowserAskTake : BrowserAsk

@Serializable
data object BrowserAskRelease : BrowserAsk

@Serializable
data object BrowserAskBack : BrowserAsk

@Serializable
data object BrowserAskForward : BrowserAsk

@Serializable
data object BrowserAskReload : BrowserAsk

@Serializable
data object BrowserAskStop : BrowserAsk

// An address, or words to search for.
@Serializable
data class BrowserAskOpen(
    val address: String,
) : BrowserAsk

@Serializable
data object BrowserAskNewTab : BrowserAsk

@Serializable
data class BrowserAskSelect(
    val tab: String,
) : BrowserAsk

@Serializable
data class BrowserAskClose(
    val tab: String,
) : BrowserAsk

// Forgets what the site of this address keeps in the browser: its cookies, the sign-in among them, and what its
// pages store. The address is the one the person was asked about, as the page may have gone on since.
@Serializable
data class BrowserAskForget(
    val address: String,
) : BrowserAsk

// The person used the page the app's browser engine draws, which is theirs and the bot's at once: the bot's next
// step in the browser waits for them to pause.
@Serializable
data object BrowserAskTouch : BrowserAsk

// The part of the page at this place, in the page's CSS pixels, is what the person's next message is about. Done
// whoever holds the browser, as it changes nothing in the page.
@Serializable
data class BrowserAskPoint(
    val x: Double,
    val y: Double,
) : BrowserAsk

// The next message is about no part of the page after all.
@Serializable
data object BrowserAskUnpoint : BrowserAsk

// A `kind` this app does not know yet.
data class BrowserAskUnknown(val tag: String) : BrowserAsk

object BrowserAskSerializer : TaggedSerializer<BrowserAsk>("BrowserAsk", "kind", {
    listOf(
        Case("take", BrowserAskTake::class, BrowserAskTake.serializer()),
        Case("release", BrowserAskRelease::class, BrowserAskRelease.serializer()),
        Case("back", BrowserAskBack::class, BrowserAskBack.serializer()),
        Case("forward", BrowserAskForward::class, BrowserAskForward.serializer()),
        Case("reload", BrowserAskReload::class, BrowserAskReload.serializer()),
        Case("stop", BrowserAskStop::class, BrowserAskStop.serializer()),
        Case("open", BrowserAskOpen::class, BrowserAskOpen.serializer()),
        Case("new_tab", BrowserAskNewTab::class, BrowserAskNewTab.serializer()),
        Case("select", BrowserAskSelect::class, BrowserAskSelect.serializer()),
        Case("close", BrowserAskClose::class, BrowserAskClose.serializer()),
        Case("forget", BrowserAskForget::class, BrowserAskForget.serializer()),
        Case("touch", BrowserAskTouch::class, BrowserAskTouch.serializer()),
        Case("point", BrowserAskPoint::class, BrowserAskPoint.serializer()),
        Case("unpoint", BrowserAskUnpoint::class, BrowserAskUnpoint.serializer()),
    )
}, ::BrowserAskUnknown, { (it as? BrowserAskUnknown)?.tag })
