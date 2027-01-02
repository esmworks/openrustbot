package com.openrustbot.phone.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxSize
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.lazy.rememberLazyListState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.material3.HorizontalDivider
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.derivedStateOf
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.shadow
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.openrustbot.kit.AuthorBot
import com.openrustbot.kit.AuthorPerson
import com.openrustbot.kit.Card
import com.openrustbot.kit.ChatMessage
import com.openrustbot.kit.ChatState
import com.openrustbot.kit.LiveTurn
import com.openrustbot.kit.Mark
import com.openrustbot.kit.Part
import com.openrustbot.kit.marks
import com.openrustbot.phone.Page
import com.openrustbot.phone.Phone
import com.openrustbot.phone.R
import com.openrustbot.phone.Session
import kotlinx.coroutines.launch

/** A line of the chat, from a day's date to a bot's words. */
private sealed interface Row {
    val key: String

    data class Day(val at: Long, val over: String) : Row {
        override val key get() = "day-$over"
    }

    data object New : Row {
        override val key get() = "new"
    }

    data class Happened(val id: String, val mark: Mark, val name: String) : Row {
        override val key get() = "mark-$id"
    }

    /** `first` of its sender's run of messages, which stand closer together than others; `folds` has its turn's button. */
    data class Said(val message: ChatMessage, val first: Boolean, val folds: Boolean = false, val pending: Boolean = false) : Row {
        override val key get() = "m-${message.id}"
    }

    data class Asked(val card: Card) : Row {
        override val key get() = "card-${card.id}"
    }

    data class Live(val turn: LiveTurn, val rest: List<Part>) : Row {
        override val key get() = "live-${turn.turn}"
    }
}

/** A silence this long dates the next message again. */
private const val QUIET = 15 * 60_000L

private fun laid(state: ChatState, open: Set<String>): List<Row> {
    val rows = state.rows(open::contains)
    val happened = marks(state.messages, state.live != null)
    val newAt = state.firstNew?.let { rows.lineOver(it.id) }
    return buildList {
        var before: ChatMessage? = null
        fun day(m: ChatMessage) {
            if (before.let { it == null || m.createdAt - it.createdAt >= QUIET }) add(Row.Day(m.createdAt, m.id))
        }
        for (m in rows.messages) {
            val mark = happened[m.id]
            // What tells of something that happened is a line, or for a run already told nothing.
            if (m.event != null && mark == null) continue
            day(m)
            if (m.id == newAt) add(Row.New)
            if (mark != null) add(Row.Happened(m.id, mark.first, mark.second)) else add(Row.Said(m, before?.author != m.author || before?.event != null, m.id in rows.folding))
            before = m
        }
        state.unplacedCards(rows.messages).forEach { add(Row.Asked(it)) }
        state.live?.let { add(Row.Live(it, state.liveRest)) }
        for (m in state.pending) {
            day(m)
            add(Row.Said(m, before?.author != m.author || state.live != null, pending = true))
            before = m
        }
    }
}

/** A chat: its messages, the cards its bot asks with, and the field to write in. */
@Composable
fun ColumnScope.ChatScreen(phone: Phone, session: Session, state: ChatState, chat: String) {
    DisposableEffect(chat) {
        session.store.select(chat)
        phone.notices.clear(chat)
        onDispose { session.store.hide(chat) }
    }
    ChatHeader(phone, state, chat)
    // The store turns to this chat just after the first frame.
    if (state.chat != chat) return Spacer(Modifier.weight(1f))

    var open by remember(chat) { mutableStateOf(emptySet<String>()) }
    val rows = remember(state, open) { laid(state, open) }
    val list = rememberLazyListState()
    val scope = rememberCoroutineScope()

    // A chat opens where its new messages begin, and at its end when there are none.
    LaunchedEffect(chat) {
        val at = rows.asReversed().indexOfFirst { it is Row.New }
        // Counted from the bottom, past the chat's end mark; the line comes near the top of the screen.
        if (at >= 0) list.scrollToItem(at + 1, -(list.layoutInfo.viewportSize.height * 3 / 4))
    }
    // The person's own message is always seen going.
    val sent = state.pending.lastOrNull()?.id
    LaunchedEffect(sent) { if (sent != null) list.scrollToItem(0) }

    Box(Modifier.weight(1f).fillMaxWidth()) {
        LazyColumn(Modifier.fillMaxSize(), list, reverseLayout = true) {
            // The list stays by its lowest line on screen. This one is always there, so at the end it stays at the end.
            item("end") { Spacer(Modifier.height(12.dp)) }
            items(rows.asReversed(), { it.key }, { it::class }) { row ->
                Box(Modifier.fillMaxWidth().padding(horizontal = 12.dp)) {
                    when (row) {
                        is Row.Day -> DayLine(row.at)
                        is Row.New -> NewLine()
                        is Row.Happened -> HappenedLine(row.mark, row.name)
                        is Row.Asked -> Box(Modifier.padding(top = 12.dp)) { CardView(session, state, row.card) }
                        is Row.Live -> LiveView(session, state, row.turn, row.rest, row.turn.turn in open)
                        is Row.Said -> {
                            val turn = row.message.turn ?: row.message.id
                            MessageView(
                                session, state, row.message, row.first, row.pending,
                                steps = turn in open, folds = row.folds,
                            ) { open = if (turn in open) open - turn else open + turn }
                        }
                    }
                }
            }
        }
        val away by remember(list) { derivedStateOf { list.firstVisibleItemIndex > 3 } }
        if (away) {
            Box(Modifier.align(Alignment.BottomEnd).padding(12.dp).shadow(4.dp, CircleShape).background(palette.card, CircleShape)) {
                IconButton(Glyph.ChevronDown, stringResource(R.string.to_latest)) { scope.launch { list.scrollToItem(0) } }
            }
        }
    }
    Composer(session, state, chat)
}

@Composable
private fun ChatHeader(phone: Phone, state: ChatState, id: String) {
    val chat = state.chats.firstOrNull { it.id == id }
    val bot = chat?.takeIf { it.group == null }?.let { state.bot(it.bot) }
    PageBar({ phone.back() }, stringResource(R.string.back), {
        Row(Modifier.weight(1f).padding(end = 4.dp), Arrangement.spacedBy(10.dp), Alignment.CenterVertically) {
            if (bot != null) BotAvatar(bot, 34.dp) else chat?.group?.let { GroupFace(it.bots, 34.dp) }
            Column(Modifier.weight(1f)) {
                Say(bot?.name ?: chat?.title.orEmpty(), 17.sp, weight = FontWeight.SemiBold, lines = 1)
                val under = if (bot != null) chat.title else chat?.group?.let { g -> (g.bots.map { it.name } + (listOf(g.owner) + g.people).map { it.name }).joinToString(", ") }
                val line = if (state.connected) under else stringResource(if (state.problem == null) R.string.connecting_to else R.string.unreachable)
                if (!line.isNullOrBlank() && line != bot?.name) Say(line, 13.sp, palette.mutedText, lines = 1)
            }
        }
    }) {
        if (bot != null && chat.fromBot == null) {
            // From the list of chats this one was opened in, back is the way there.
            IconButton(Glyph.MessageCircle, stringResource(R.string.chats)) {
                if (phone.pages.getOrNull(phone.pages.size - 2) == Page.Chats(bot.id)) phone.back() else phone.show(Page.Chats(bot.id))
            }
        }
    }
    HorizontalDivider(color = palette.border)
}

@Composable
private fun DayLine(at: Long) {
    val context = LocalContext.current
    val words = remember(at) {
        android.text.format.DateUtils.getRelativeDateTimeString(
            context, at, android.text.format.DateUtils.DAY_IN_MILLIS, android.text.format.DateUtils.DAY_IN_MILLIS * 2, 0,
        ).toString()
    }
    Box(Modifier.fillMaxWidth().padding(top = 20.dp, bottom = 4.dp), Alignment.Center) { Say(words, 13.sp, palette.mutedText) }
}

@Composable
private fun NewLine() {
    Row(Modifier.fillMaxWidth().padding(top = 16.dp), Arrangement.spacedBy(10.dp), Alignment.CenterVertically) {
        HorizontalDivider(Modifier.weight(1f), color = palette.unread)
        Say(stringResource(R.string.new_messages), 13.sp, palette.unread, FontWeight.SemiBold)
        HorizontalDivider(Modifier.weight(1f), color = palette.unread)
    }
}

@Composable
private fun HappenedLine(mark: Mark, name: String) {
    val words = stringResource(when (mark) {
        Mark.RunGoing -> R.string.mark_run_going
        Mark.RunDone -> R.string.mark_run_done
        Mark.Created -> R.string.mark_created
        Mark.Updated -> R.string.mark_updated
        Mark.Deleted -> R.string.mark_deleted
        Mark.Stopped -> R.string.mark_stopped
    })
    Row(Modifier.fillMaxWidth().padding(top = 14.dp), Arrangement.spacedBy(8.dp, Alignment.CenterHorizontally), Alignment.CenterVertically) {
        GlyphIcon(if (mark == Mark.Stopped) Glyph.TriangleAlert else Glyph.Clock, 15.dp, if (mark == Mark.Stopped) palette.amber else palette.mutedText)
        Say("$words: $name", 14.sp, palette.mutedText, lines = 2, modifier = Modifier.weight(1f, fill = false))
    }
}

/** Who wrote a message, where the chat does not make it plain. */
fun ChatState.named(m: ChatMessage): String? {
    val here = openChat
    return when (val who = m.author) {
        is AuthorBot -> who.name.takeIf { here?.group != null || here?.fromBot != null || (here != null && who.id != here.bot) }
        is AuthorPerson -> who.name.takeIf { who.id != me }
        else -> null
    }
}
