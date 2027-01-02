package com.openrustbot.kit

import kotlinx.coroutines.flow.MutableStateFlow
import kotlinx.coroutines.flow.StateFlow
import kotlinx.coroutines.flow.asStateFlow

/**
 * Every chat as the server describes it, the open one shown. The rules match the iPhone app's store and the desktop's
 * (`crates/client`): `hello` drops the live turn (a snapshot follows); a saved message is kept once by id, replaces the
 * pending copy with its nonce and ends the turn that wrote it; `delta` and `tool` change only the turn they name; a
 * `card` is kept by id and shows in the live turn it belongs to.
 *
 * It is changed from one thread, the screen's.
 */
class ChatStore(private val clock: () -> Long = System::currentTimeMillis) {
    private val started = clock()
    private val shown = MutableStateFlow(ChatState(newFrom = started))
    val state: StateFlow<ChatState> = shown.asStateFlow()

    /** What was kept turned out to be from another history; the feed subscribes again from the start. */
    internal var startOver = false

    /** Words of the server that could not be read, the last few, for a report of what went wrong. */
    val unreadable = ArrayDeque<String>()

    private inline fun change(next: (ChatState) -> ChatState) {
        shown.value = next(shown.value)
    }

    // What the person does.

    fun select(chat: String) = change { s ->
        val now = clock()
        // The chat on screen may be opened again as its view changes; it is the same visit.
        val visits = if (chat != s.chat || !s.showing) listOf(Visit(s.readUntil(chat), now)) else s.visits
        val left = if (s.chat != null && s.showing) s.seen + (s.chat to now) else s.seen
        s.copy(chat = chat, showing = true, visits = visits, seen = left + (chat to now), unread = s.unread - chat)
    }

    /** The open chat went off screen: what a bot writes in it from now on is new. */
    fun hide(chat: String) = change { s ->
        if (chat != s.chat || !s.showing) s else s.copy(showing = false, seen = s.seen + (chat to clock()))
    }

    /** The app left the screen with this chat open: what comes from now on is not seen as it comes. */
    fun away() = change { s ->
        if (s.chat == null || !s.showing) s else s.copy(seen = s.seen + (s.chat to clock()))
    }

    /** The app is on the screen again, on the chat it was left on. */
    fun back() = change { s ->
        val read = s.chat?.let { s.seen[it] }
        if (read == null || !s.showing) return@change s
        // Only the last visit that found something still has a line to keep.
        val kept = s.visits.lastOrNull { it.firstNew(s.messages, s.me) != null }
        s.copy(visits = listOfNotNull(kept, Visit(read, clock())))
    }

    fun setMe(id: String?) = change { it.copy(me = id) }

    fun setConnection(connected: Boolean, problem: String?) = change { it.copy(connected = connected, problem = problem) }

    fun setCatalog(s: ServerState) =
        setCatalog(s.bots, s.groups.orEmpty(), s.chats, s.routines.orEmpty(), s.places.orEmpty())

    fun setCatalog(
        bots: List<Bot>,
        groups: List<Group> = emptyList(),
        chats: List<Chat> = emptyList(),
        routines: List<Routine> = emptyList(),
        places: List<BotPlace> = emptyList(),
    ) = change {
        it.copy(
            bots = bots, groups = groups.sortedBy(Group::position), chats = chats, routines = routines,
            places = places.associateBy(BotPlace::bot), catalogStale = false,
        )
    }

    /** A chat the phone was given in an answer, before the server's message about it arrives. */
    fun putChat(chat: Chat) = change { it.copy(chats = it.chats.put(chat, Chat::id)) }

    /** A card the phone was given in an answer, before the server's message about it arrives. */
    fun putCard(card: Card) = change { it.copy(cards = it.cards + (card.id to card)) }

    fun addPending(message: ChatMessage) = change { it.copy(unconfirmed = it.unconfirmed + message) }

    /**
     * The nonce to send this under: that of the failed sending it repeats, so the server takes the two for one message,
     * else none. Changed words, files or another message to answer make another message.
     */
    fun nonceOfUnsent(chat: String, text: String, files: List<String>, replyTo: String?): String? =
        state.value.unsent[chat]?.lastOrNull { it.text == text && it.files == files && it.replyTo == replyTo }?.nonce

    /**
     * Notes a sending that failed. False when the message is in the chat already: only the answer was lost, and there
     * is nothing to put back.
     */
    fun couldNotSend(message: Unsent): Boolean {
        change { s -> s.copy(unconfirmed = s.unconfirmed.filter { it.clientNonce != message.nonce }) }
        if (state.value.saved[message.chat].orEmpty().any { it.clientNonce == message.nonce }) return false
        change { s ->
            val others = s.unsent[message.chat].orEmpty().filter { it.nonce != message.nonce }
            s.copy(unsent = s.unsent + (message.chat to (others + message).takeLast(UNSENT_MAX)))
        }
        return true
    }

    /**
     * Keeps what was written in `chat` and not sent; nothing written keeps nothing. The field of a chat whose card asks
     * for a secret holds that secret, which is never kept: drafts are written to the phone with the rest.
     */
    fun keepDraft(chat: String, text: String) {
        if (!state.value.asksSecret(chat)) setDraft(chat, text)
    }

    /** Adds `text` after what is kept for `chat`: words that could not be sent from a chat the person has left since. */
    fun addToDraft(chat: String, text: String) {
        val kept = state.value.drafts[chat]?.trim().orEmpty()
        setDraft(chat, if (kept.isEmpty()) text else "$kept\n\n$text")
    }

    /** What was kept for `chat`, taken out: once back in its field it is the field's. */
    fun takeDraft(chat: String): String {
        val kept = state.value.drafts[chat] ?: return ""
        change { it.copy(drafts = it.drafts - chat) }
        return kept
    }

    private fun setDraft(chat: String, text: String) = change {
        it.copy(drafts = if (text.isBlank()) it.drafts - chat else it.drafts + (chat to text))
    }

    /**
     * Keeps what was filled in on `card` and not sent, so a chat left and opened again shows it. It is written to the
     * phone with the rest, so a secret is never among it.
     */
    fun keepAnswers(card: Card, answers: CardAnswers) {
        if (card.state != CardState.Pending) return
        val secrets = card.spec.secrets
        val kept = CardAnswers(
            answers.chosen.filter { (id, picked) -> id !in secrets && picked.isNotEmpty() },
            answers.written.filterKeys { it !in secrets },
        )
        change { it.copy(cardAnswers = if (kept == CardAnswers()) it.cardAnswers - card.id else it.cardAnswers + (card.id to kept)) }
    }

    // What the phone kept.

    /**
     * What was kept on this phone, shown until the feed brings what changed since. The feed then goes on from its rev;
     * the chats count as caught up so they show at once.
     */
    fun restore(kept: StoreSnapshot) {
        setCatalog(kept.bots, kept.groups, kept.chats, kept.routines, kept.places)
        change { s ->
            val cards = kept.cards.associateBy(Card::id)
            s.copy(
                me = kept.me?.id,
                cards = cards,
                saved = kept.messages,
                latest = kept.messages.mapNotNull { (chat, list) -> list.lastOrNull { it.listable }?.let { chat to it } }.toMap(),
                newFrom = kept.messages.values.mapNotNull { it.lastOrNull()?.createdAt }.maxOrNull() ?: started,
                seen = kept.reads + s.seen,
                unread = kept.unread,
                lastRev = kept.lastRev,
                caughtUp = true,
                drafts = kept.drafts + s.drafts,
                cardAnswers = kept.cardAnswers.filterKeys { cards[it]?.state == CardState.Pending } + s.cardAnswers,
            )
        }
    }

    /** Everything saved so far; none before the feed has brought anything, as there is nothing to keep then. */
    fun snapshot(me: Person?, people: List<PersonInfo>): StoreSnapshot? {
        val s = state.value
        val rev = s.lastRev ?: return null
        if (!s.caughtUp) return null
        return StoreSnapshot(
            StoreSnapshot.VERSION, rev, me, people, s.bots, s.groups, s.chats, s.routines, s.places.values.toList(), s.cards.values.toList(),
            s.saved, s.drafts, s.cardAnswers, s.unread, s.unread.associateWith { s.readUntil(it) },
        )
    }

    // What the feed brings.

    /**
     * Everything the feed brought since the last time, in one pass, so the screen is drawn once for all of it. After a
     * `hello` of another history the rest is left: the feed asks for everything again.
     */
    fun apply(words: List<Result<ServerMsg>>) {
        var s = state.value
        for (word in words) {
            s = word.fold({ next(s, it) }, { e ->
                unreadable.addLast(e.message ?: e.toString())
                if (unreadable.size > UNREADABLE_MAX) unreadable.removeFirst()
                s
            })
            if (startOver) break
        }
        shown.value = s
    }

    fun apply(event: ServerMsg) = apply(listOf(Result.success(event)))

    internal fun apply(json: String) = apply(listOf(runCatching { wire.decodeFromString<ServerMsg>(json) }))

    private fun next(s: ChatState, event: ServerMsg): ChatState = when (event) {
        is ServerMsgHello -> hello(s, event)
        is ServerMsgMessage -> message(s.advanced(event.rev), event.message)
        is ServerMsgMessagesDeleted -> s.advanced(event.rev).let { n ->
            n.copy(
                latest = if (n.latest[event.chat]?.id in event.ids) n.latest - event.chat else n.latest,
                saved = n.saved[event.chat]?.let { list -> n.saved + (event.chat to list.filter { it.id !in event.ids }) } ?: n.saved,
            )
        }
        is ServerMsgCard -> s.advanced(event.rev).let { n ->
            val card = event.card
            n.copy(
                cards = n.cards + (card.id to card),
                cardAnswers = if (card.state == CardState.Pending) n.cardAnswers else n.cardAnswers - card.id,
            ).live(card.chat, card.turn) { l -> if (PartCard(card.id) in l.parts) l else l.copy(parts = l.parts + PartCard(card.id)) }
        }

        is ServerMsgTurnStarted -> s.copy(lives = s.lives + (event.chat to LiveTurn(event.turn, event.bot)))
        is ServerMsgTurnSnapshot -> s.copy(lives = s.lives + (event.chat to LiveTurn(event.turn, event.bot, event.parts)))
        is ServerMsgTurnPlaced -> s.live(event.chat, event.turn) { it.copy(parts = TurnPieces.place(event.message, it.parts)) }
        is ServerMsgDelta -> s.live(event.chat, event.turn) { l ->
            val closed = l.thoughtClosed(clock())
            closed.copy(summingUp = false, parts = TurnPieces.add(event.text, closed.parts))
        }
        is ServerMsgThought -> s.live(event.chat, event.turn) { l ->
            val open = (l.parts.lastOrNull() as? PartThought)?.takeIf { it.endedAt == null }
            val parts = if (open != null) l.parts.dropLast(1) + open.copy(text = open.text + event.text) else l.parts + PartThought(event.text, event.at)
            l.copy(summingUp = false, parts = parts)
        }
        is ServerMsgTool -> s.live(event.chat, event.turn) { tool(it, event) }
        is ServerMsgWriting -> s.live(event.chat, event.turn) { it.copy(writing = event) }
        is ServerMsgSummingUp -> s.live(event.chat, event.turn) { it.copy(summingUp = event.on) }

        is ServerMsgBot -> s.catalog(event.rev) { it.copy(bots = it.bots.put(event.bot, Bot::id)) }
        // The person's chats with it stay, to read.
        is ServerMsgBotUnshared -> s.catalog(event.rev) { n -> n.copy(bots = n.bots.filter { it.id != event.id }) }
        is ServerMsgGroup -> s.catalog(event.rev) { it.copy(groups = it.groups.put(event.group, Group::id).sortedBy(Group::position)) }
        is ServerMsgGroupDeleted -> s.catalog(event.rev) { n -> n.copy(groups = n.groups.filter { it.id != event.id }) }
        is ServerMsgChat -> s.catalog(event.rev) { it.copy(chats = it.chats.put(event.chat, Chat::id)) }
        is ServerMsgRoutine -> s.catalog(event.rev) { it.copy(routines = it.routines.put(event.routine, Routine::id)) }
        is ServerMsgRoutineDeleted -> s.catalog(event.rev) { n -> n.copy(routines = n.routines.filter { it.id != event.id }) }
        is ServerMsgPlaces -> s.catalog(event.rev) { n -> n.copy(places = n.places + event.places.associateBy(BotPlace::bot)) }
        is ServerMsgChatsDeleted -> chatsDeleted(s.advanced(event.rev), event.chats.toSet())
        is ServerMsgChatsRead -> reads(s, event.reads)
        is ServerMsgPeopleChanged -> s.copy(peopleChanges = s.peopleChanges + 1)

        // These are shown and answered on the computer; here only the place in the feed is kept.
        is ServerMsgTask -> s.advanced(event.rev)
        is ServerMsgTaskDeleted -> s.advanced(event.rev)
        is ServerMsgSkillSuggestionsChanged -> s.advanced(event.rev)
        is ServerMsgInstructionSuggestionsChanged -> s.advanced(event.rev)
        is ServerMsgNoteSuggestionsChanged -> s.advanced(event.rev)
        is ServerMsgGithubReposChanged -> s.advanced(event.rev)
        is ServerMsgBehaviourCasesChanged -> s.advanced(event.rev)
        is ServerMsgConnectionsChanged -> s.advanced(event.rev)
        is ServerMsgProfileChanged -> s.advanced(event.rev)
        else -> s
    }

    private fun hello(s: ChatState, h: ServerMsgHello): ChatState {
        val met = s.copy(minApp = h.minApp.ifEmpty { null }, lives = emptyMap(), peopleChanges = s.peopleChanges + 1)
        if (s.lastRev != null && h.rev < s.lastRev) {
            // The server's history ends before what this phone kept, so what it kept came from another one (a reset
            // data folder, another server at the address). The messages go; the feed asks for all again.
            startOver = true
            return met.copy(
                saved = emptyMap(), latest = emptyMap(), cards = emptyMap(), unread = emptySet(), reads = emptyMap(),
                lastRev = null, caughtUp = false, connectedAt = null,
            )
        }
        return met.copy(connectedAt = h.rev, caughtUp = s.caughtUp || h.rev <= (s.lastRev ?: 0))
    }

    private fun message(s: ChatState, m: ChatMessage): ChatState {
        val newest = m.listable && (s.latest[m.chat]?.createdAt ?: Long.MIN_VALUE) <= m.createdAt
        val unseen = (m.chat != s.chat || !s.showing) && m.author is AuthorBot && m.createdAt > maxOf(started, s.seen[m.chat] ?: 0)
        val list = s.saved[m.chat].orEmpty()
        val at = list.indexOfFirst { it.id == m.id }
        val now = when {
            at >= 0 -> list.toMutableList().also { it[at] = m }
            list.isEmpty() || list.last().createdAt <= m.createdAt -> list + m
            else -> (list + m).sortedBy(ChatMessage::createdAt)
        }
        val next = s.copy(
            saved = s.saved + (m.chat to now),
            latest = if (newest) s.latest + (m.chat to m) else s.latest,
            unread = if (unseen) s.unread + m.chat else s.unread,
            lives = if (m.turn != null && s.lives[m.chat]?.turn == m.turn) s.lives - m.chat else s.lives,
        )
        return if (m.clientNonce == null) next else arrived(next, m.chat, m.clientNonce)
    }

    /**
     * A message with `nonce` came to `chat`: its pending copy goes, and one thought unsent did reach the server, so its
     * words are taken out of the chat's draft. The open chat's draft is in its field, which `arrivedLate` tells.
     */
    private fun arrived(s: ChatState, chat: String, nonce: String): ChatState {
        val met = s.copy(unconfirmed = s.unconfirmed.filter { it.clientNonce != nonce })
        val late = s.unsent[chat]?.firstOrNull { it.nonce == nonce } ?: return met
        val rest = s.drafts[chat]?.let(late::takenOut)
        return met.copy(
            unsent = s.unsent + (chat to s.unsent[chat].orEmpty().filter { it.nonce != nonce }),
            drafts = if (rest == null) s.drafts else if (rest.isBlank()) s.drafts - chat else s.drafts + (chat to rest),
            arrivedLate = late,
        )
    }

    private fun tool(live: LiveTurn, t: ServerMsgTool): LiveTurn {
        val writing = live.writing?.takeIf { it.id == t.id && t.status == ToolStatus.Running }
        val l = live.thoughtClosed(clock()).copy(writing = writing)
        val at = l.parts.indexOfFirst { it is PartTool && it.id == t.id }
        // A step begun before may end while the bot sums up; a new one says that is over.
        if (at < 0) return l.copy(summingUp = false, parts = l.parts + PartTool(t.id, t.name, t.status, t.title, t.error))
        // A title or an error once said stays; a later word on the call's status does not take it away.
        val before = l.parts[at] as PartTool
        val now = before.copy(status = t.status, title = t.title ?: before.title, error = t.error ?: before.error)
        return l.copy(parts = l.parts.toMutableList().also { it[at] = now })
    }

    private fun chatsDeleted(s: ChatState, gone: Set<String>): ChatState {
        val cards = s.cards.filterValues { it.chat !in gone }
        return s.copy(
            chats = s.chats.filter { it.id !in gone },
            latest = s.latest - gone, unread = s.unread - gone, saved = s.saved - gone, lives = s.lives - gone,
            drafts = s.drafts - gone, unsent = s.unsent - gone, seen = s.seen - gone, reads = s.reads - gone,
            unconfirmed = s.unconfirmed.filter { it.chat !in gone },
            cards = cards, cardAnswers = s.cardAnswers.filterKeys { it in cards },
        )
    }

    /** The server said how far the person has read, on whichever device. */
    private fun reads(s: ChatState, told: List<ChatRead>): ChatState {
        fun Map<String, Long>.upTo() = this + told.map { it.chat to maxOf(this[it.chat] ?: 0, it.at) }
        val n = s.copy(reads = s.reads.upTo(), seen = s.seen.upTo())
        return n.copy(unread = n.unread - told.map { it.chat }.filter(n::isRead).toSet())
    }

    private fun ChatState.advanced(rev: Long) =
        copy(lastRev = maxOf(lastRev ?: 0, rev), caughtUp = caughtUp || (connectedAt != null && rev >= connectedAt))

    /**
     * Moves the rev on and makes `change`, unless the feed is bringing it again from before it connected: the bots and
     * the rest were read from the server just before, newer than any of those.
     */
    private inline fun ChatState.catalog(rev: Long, change: (ChatState) -> ChatState): ChatState {
        val n = advanced(rev)
        return if (n.connectedAt != null && !n.caughtUp) n.copy(catalogStale = true) else change(n)
    }

    private inline fun ChatState.live(chat: String, turn: String, change: (LiveTurn) -> LiveTurn): ChatState {
        val l = lives[chat]?.takeIf { it.turn == turn } ?: return this
        return copy(lives = lives + (chat to change(l)))
    }

    private fun <T> List<T>.put(item: T, id: (T) -> String): List<T> {
        val at = indexOfFirst { id(it) == id(item) }
        return if (at < 0) this + item else toMutableList().also { it[at] = item }
    }

    private companion object {
        /** How many failed messages of a chat are remembered. */
        const val UNSENT_MAX = 10
        const val UNREADABLE_MAX = 20
    }
}
