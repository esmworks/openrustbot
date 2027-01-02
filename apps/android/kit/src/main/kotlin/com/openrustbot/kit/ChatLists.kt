package com.openrustbot.kit

/** A section of the bot list: a folder or a space by its group, or one of the two without a group. */
sealed interface ListSection {
    data class InGroup(val group: Group) : ListSection
    data object Own : ListSection
    data object Shared : ListSection
}

/** The bot list as it is drawn: who waits for an answer first, then the pinned ones, then the rest by section. */
data class BotSections(val waiting: List<Bot>, val pinned: List<Bot>, val sections: List<Pair<ListSection, List<Bot>>>)

/** A bot's own chats to list, the one written in last first; those put away show only with something new in them. */
fun ChatState.listedChats(bot: String, now: Long): List<Chat> = chatsOf(bot)
    .filter { (it.archived != true && (it.snoozedUntil ?: 0) <= now) || it.id in unread }
    .sortedByDescending { latest[it.id]?.createdAt ?: 0 }

/** The bots that wait for the person in one of their own chats, or in the group chat named. */
fun ChatState.waits(chat: String) = cards.values.any { it.chat == chat && it.state == CardState.Pending && othersToAnswer(it) == null }

fun ChatState.sections(query: String): BotSections {
    val typed = query.trim()
    val listed = inOrder(bots.filter { it.archived != true && (typed.isEmpty() || it.name.contains(typed, ignoreCase = true)) })
    val asking = chats.filter { waits(it.id) && it.group == null }.mapTo(HashSet()) { it.bot }
    val (waiting, rest) = listed.partition { it.id in asking }
    val (pinned, placed) = rest.partition { isPinned(it.id) }
    val known = groups.associateBy { it.id }
    val by = placed.groupBy { bot ->
        val group = known[bot.group]
        val mine = bot.owner == null || bot.owner == me
        when {
            group != null && (group.kind != null || mine) -> ListSection.InGroup(group)
            mine -> ListSection.Own
            else -> ListSection.Shared
        }
    }
    val order = groups.filter { it.kind != null }.map { ListSection.InGroup(it) } + groups.filter { it.kind == null }.map { ListSection.InGroup(it) } +
        ListSection.Own + ListSection.Shared
    return BotSections(waiting, pinned, order.mapNotNull { s -> by[s]?.let { s to it } })
}

/** The owner of a chat another person shared; none for the person's own. */
fun ChatState.othersChat(chat: String): String? = chats.firstOrNull { it.id == chat }?.owner?.takeIf { me != null && it != me }

/**
 * Who may answer the card when that is not the person: an approval or a card of the server's own in someone else's
 * shared chat is its owner's, and so is every card in a group chat they made, as its bots ask there about the owner's
 * accounts.
 */
fun ChatState.othersToAnswer(card: Card): String? {
    val group = chats.firstOrNull { it.id == card.chat }?.group
    if (group != null) return group.owner.id.takeIf { me != null && it != me }
    val approval = (card.spec as? CardSpecQuestion)?.questions?.singleOrNull()?.id == "approval"
    return if (card.byServer == true || approval) othersChat(card.chat) else null
}

/** The words before the name on a line that tells of what happened in the chat. */
enum class Mark { RunGoing, RunDone, Created, Updated, Deleted, Stopped }

/** The routines' lines of the chat by message: each run once, where it began. */
fun marks(messages: List<ChatMessage>, live: Boolean): Map<String, Pair<Mark, String>> {
    val told = HashSet<String>()
    val answered = messages.indexOfLast { it.author is AuthorBot && it.event == null }
    return buildMap {
        messages.forEachIndexed { at, m ->
            when (val e = m.event) {
                is ChatEventRoutineRun -> if (told.add(e.run)) put(m.id, (if (live && at > answered) Mark.RunGoing else Mark.RunDone) to e.name)
                is ChatEventRoutine -> put(
                    m.id,
                    when (e.change) {
                        RoutineChange.Created -> Mark.Created
                        RoutineChange.Deleted -> Mark.Deleted
                        RoutineChange.Stopped -> Mark.Stopped
                        else -> Mark.Updated
                    } to e.name,
                )
                else -> Unit
            }
        }
    }
}
