package com.openrustbot.kit

/** The turn being written now. */
data class LiveTurn(
    val turn: String,
    val bot: String,
    val parts: List<Part> = emptyList(),
    /** The file it is writing now, until the call that writes it ends or another begins. */
    val writing: ServerMsgWriting? = null,
    /** The bot sums the conversation up now, and writes nothing until that is done or it goes on. */
    val summingUp: Boolean = false,
) {
    /** The bot went on to words or a step: what it thought before them is over, and a later thought is its own. */
    internal fun thoughtClosed(now: Long): LiveTurn {
        val open = parts.lastOrNull() as? PartThought ?: return this
        if (open.endedAt != null) return this
        return copy(parts = parts.dropLast(1) + open.copy(endedAt = now))
    }
}

/**
 * Everything the screens draw, as one value that never changes: a change makes the next one, so a screen sees all of a
 * change or none of it.
 */
data class ChatState(
    /** The open chat. */
    val chat: String? = null,
    /** The open chat is on screen; a bot's words in it while it is not are new. */
    val showing: Boolean = false,
    /** The person whose copy this is, which tells their own shared chats from other people's. */
    val me: String? = null,
    val bots: List<Bot> = emptyList(),
    /** The folders and spaces, in the order of the list. */
    val groups: List<Group> = emptyList(),
    val chats: List<Chat> = emptyList(),
    val routines: List<Routine> = emptyList(),
    /** Where the person keeps each bot: pinned at the top or not, and its order. */
    val places: Map<String, BotPlace> = emptyMap(),
    /** The cards of every chat, by id; a `card` part names one. */
    val cards: Map<String, Card> = emptyMap(),
    /** Every chat's saved messages, oldest first, so a chat opened shows its own at once. */
    val saved: Map<String, List<ChatMessage>> = emptyMap(),
    /** Messages sent from here that the server has not confirmed yet, in any chat. */
    val unconfirmed: List<ChatMessage> = emptyList(),
    /** The last messages of each chat whose sending failed, until they are sent again or turn out to have arrived. */
    val unsent: Map<String, List<Unsent>> = emptyMap(),
    /** The last of those that turned out to have arrived. */
    val arrivedLate: Unsent? = null,
    /** The turn being written in each chat that has one. */
    val lives: Map<String, LiveTurn> = emptyMap(),
    /** The newest message in each chat that a list can show a line of. */
    val latest: Map<String, ChatMessage> = emptyMap(),
    /** The chats a bot wrote in, other than the open one, since they were last read. */
    val unread: Set<String> = emptySet(),
    /** How far the server said each chat is read, on whichever of the person's devices. */
    val reads: Map<String, Long> = emptyMap(),
    /** When each chat was last on this screen: the feed brings a chat again on connecting, and a message seen is not new. */
    val seen: Map<String, Long> = emptyMap(),
    /** What was written after this is new in a chat not seen yet. */
    val newFrom: Long = 0,
    /** The times the open chat came on screen that may still have new messages to show. */
    val visits: List<Visit> = emptyList(),
    /** What was written and not sent in each chat left; it comes back when the chat is opened again. */
    val drafts: Map<String, String> = emptyMap(),
    /** What was filled in on each waiting card and not sent, by card. */
    val cardAnswers: Map<String, CardAnswers> = emptyMap(),
    /** The highest rev applied; sent as `since` on the next connection. */
    val lastRev: Long? = null,
    /** The server's `rev` when the feed connected; the saved changes up to it come first. */
    val connectedAt: Long? = null,
    /** The feed has brought, once, everything saved up to when it connected. */
    val caughtUp: Boolean = false,
    /** A change to the bots and the rest was passed over while the feed brought the past again; they are read once more. */
    val catalogStale: Boolean = false,
    /** How many times the list of people may have changed. */
    val peopleChanges: Int = 0,
    /** The oldest app version the server talks to, from its last `hello`. */
    val minApp: String? = null,
    val connected: Boolean = false,
    val problem: String? = null,
) {
    /** The open chat's saved messages, oldest first. */
    val messages get() = chat?.let { saved[it] }.orEmpty()

    /** The open chat's messages sent from here that the server has not confirmed yet. */
    val pending get() = unconfirmed.filter { it.chat == chat }

    /** The turn being written in the open chat. */
    val live get() = chat?.let { lives[it] }

    val openChat get() = chats.firstOrNull { it.id == chat }

    fun bot(id: String) = bots.firstOrNull { it.id == id }

    fun isPinned(bot: String) = places[bot]?.pinned == true

    /** `bots` in the person's order: the placed ones by their position, then the rest as they came. */
    fun inOrder(bots: List<Bot>) = bots.sortedBy { places[it.id]?.position ?: Long.MAX_VALUE }

    /**
     * A bot's own chats, the newest first. A meeting's chat, a thread, a group's and one in which another bot writes to
     * this one are reached from where they belong. What follows the person's work writes in the bot's main chat, so the
     * chat made with it is left out while it is empty.
     */
    fun chatsOf(bot: String): List<Chat> {
        val work = routines.firstOrNull { it.bot == bot && it.followsWork == true && latest[it.chat] == null }?.chat
        return chats.filter {
            it.bot == bot && it.id != work && it.meeting == null && it.threadOf == null && it.group == null && it.fromBot == null
        }.asReversed()
    }

    /** The group chats the person is in, newest first. */
    val groupChats get() = chats.filter { it.group != null && it.archived != true }.asReversed()

    /** The card that waits for an answer in the open chat; what is written there answers it. */
    val waitingCard get() = cards.values.firstOrNull { it.chat == chat && it.state == CardState.Pending }

    /**
     * The open chat's waiting cards that no message shown holds: their turn is older than the messages drawn, or their
     * part has not come. They are shown after the messages, as the bot waits on them all the same.
     */
    fun unplacedCards(shown: List<ChatMessage>): List<Card> {
        val placed = (shown.flatMap { it.parts } + live?.parts.orEmpty()).filterIsInstance<PartCard>().mapTo(HashSet()) { it.id }
        return cards.values.filter { it.chat == chat && it.state == CardState.Pending && it.id !in placed }
            .sortedWith(compareBy({ it.createdAt }, { it.id }))
    }

    /** The turn of the last message, when it ended interrupted and nothing runs now: "Continue" applies to it. */
    val resumableTurn: String?
        get() {
            val last = messages.lastOrNull() ?: return null
            if (live != null || last.status != MessageStatus.Interrupted) return null
            return last.turn ?: last.id
        }

    /** The short answers the open chat's last message offers, until anyone writes after it. */
    val quickAnswers: List<String>
        get() {
            val last = messages.lastOrNull() ?: return emptyList()
            if (live != null || pending.isNotEmpty() || last.author !is AuthorBot) return emptyList()
            return last.parts.filterIsInstance<PartReplies>().lastOrNull()?.options.orEmpty()
        }

    /** Whether a card waiting in `chat` asks for a secret, which the app takes in the message field. */
    fun asksSecret(chat: String) = cards.values.any { card ->
        val asked = (card.spec as? CardSpecQuestion)?.questions
        card.chat == chat && card.state == CardState.Pending && asked?.singleOrNull()?.secret == true
    }

    /** The version the server asks for when `mine` is older than the oldest it talks to. */
    fun needsNewerApp(mine: String) = minApp?.takeIf { versionOlder(mine, it) }

    /** What the open chat shows, read by whoever looks at it; none while no chat is on screen. */
    val onScreen: ReadPoint?
        get() {
            val last = messages.lastOrNull() ?: return null
            return if (showing) ReadPoint(last.chat, last.createdAt) else null
        }

    /** Whether the last words bots wrote in `chat`, of those this phone has, were read by what the server said. */
    internal fun isRead(chat: String): Boolean {
        val read = reads[chat] ?: return false
        val last = saved[chat]?.lastOrNull { it.author is AuthorBot } ?: return false
        return last.createdAt <= read
    }

    internal fun readUntil(chat: String) = seen[chat] ?: newFrom

    /** Where the open chat's new messages start. The line stays while the person reads on. */
    val firstNew get() = if (showing) visits.asReversed().firstNotNullOfOrNull { it.firstNew(messages, me) } else null

    /** The open chat's rows, top to bottom; `open` says which turns show their steps. */
    fun rows(open: (String) -> Boolean) = TurnPieces.laid(messages, live, open)

    /** What the running turn wrote since the last message that came while it ran. */
    val liveRest: List<Part>
        get() {
            val parts = live?.parts ?: return emptyList()
            val known = messages.mapTo(HashSet()) { it.id }
            return TurnPieces.divide(parts, known::contains).second
        }
}

/** How far a chat is read: up to the time of a message, by the server's clock. */
data class ReadPoint(val chat: String, val at: Long)

/**
 * The first message bots wrote in the open chat since the person last had it on screen. `whole`: the chat starts with
 * it, so no line tells the new from the old.
 */
data class FirstNew(val id: String, val whole: Boolean)

/**
 * One time the open chat came on screen. What was written after `read`, when it was last seen, and before `opened` is
 * new; what is written while the person looks at it is not.
 */
data class Visit(val read: Long, val opened: Long) {
    /** The person's own words end what is new: they answered from another device, having read what came before. */
    fun firstNew(messages: List<ChatMessage>, me: String?): FirstNew? {
        val before = messages.takeWhile { it.createdAt < opened }
        val own = before.indexOfLast { (it.author as? AuthorPerson)?.id.let { id -> id != null && id == me } }
        val at = (own + 1 until before.size).firstOrNull {
            val m = before[it]
            m.event == null && m.createdAt > read && m.author is AuthorBot
        } ?: return null
        return FirstNew(before[at].id, at == 0)
    }
}

/** Whether a list can show a line of the message: it has words, a file, a question or why it failed. */
val ChatMessage.listable
    get() = !error.isNullOrBlank() || parts.any {
        when (it) {
            is PartText -> it.text.isNotBlank()
            is PartFile, is PartCard -> true
            else -> false
        }
    }

/**
 * Whether version `a` comes before `b`, both `major.minor.patch` (missing parts are 0, a `-pre` or `+build` tail is
 * left out). A version that cannot be read is never older, so a strange one does not lock the app out.
 */
fun versionOlder(a: String, b: String): Boolean {
    fun parts(v: String): List<Int>? {
        val numbers = v.trim().trimStart('v').split('-', '+').first().split('.').map { it.toIntOrNull() }
        return if (null in numbers) null else numbers.filterNotNull()
    }
    val x = parts(a) ?: return false
    val y = parts(b) ?: return false
    for (i in 0 until maxOf(x.size, y.size)) {
        val (p, q) = x.getOrElse(i) { 0 } to y.getOrElse(i) { 0 }
        if (p != q) return p < q
    }
    return false
}
