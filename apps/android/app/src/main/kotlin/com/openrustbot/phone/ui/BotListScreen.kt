package com.openrustbot.phone.ui

import android.content.Context
import android.text.format.DateFormat
import android.text.format.DateUtils
import androidx.compose.foundation.background
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.PaddingValues
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.Spacer
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.lazy.grid.GridCells
import androidx.compose.foundation.lazy.grid.GridItemSpan
import androidx.compose.foundation.lazy.grid.LazyGridScope
import androidx.compose.foundation.lazy.grid.LazyVerticalGrid
import androidx.compose.foundation.lazy.grid.items
import androidx.compose.foundation.lazy.LazyColumn
import androidx.compose.foundation.lazy.items
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.saveable.rememberSaveable
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.openrustbot.kit.AuthorPerson
import com.openrustbot.kit.Bot
import com.openrustbot.kit.Chat
import com.openrustbot.kit.ChatMessage
import com.openrustbot.kit.ChatState
import com.openrustbot.kit.ListSection
import com.openrustbot.kit.PartCard
import com.openrustbot.kit.PartFile
import com.openrustbot.kit.PartText
import com.openrustbot.kit.listedChats
import com.openrustbot.kit.sections
import com.openrustbot.kit.unmarked
import com.openrustbot.kit.waits
import com.openrustbot.phone.Page
import com.openrustbot.phone.Phone
import com.openrustbot.phone.R
import com.openrustbot.phone.Session
import java.util.Calendar
import java.util.Date
import java.util.Locale

/** When something was, as short as says it: the clock today, the weekday within a week, else the day. */
fun shortTime(context: Context, at: Long, now: Long = System.currentTimeMillis()): String {
    val year = { ms: Long -> Calendar.getInstance().apply { timeInMillis = ms }.get(Calendar.YEAR) }
    val form = when {
        DateUtils.isToday(at) -> return DateFormat.getTimeFormat(context).format(Date(at))
        at <= now && now - at < 6 * DateUtils.DAY_IN_MILLIS -> "EEE"
        year(at) != year(now) -> "ddMMyy"
        else -> "ddMM"
    }
    return DateFormat.format(DateFormat.getBestDateTimePattern(Locale.getDefault(), form), Date(at)).toString()
}

/** A message on one line, for a list: its words, else what it carries. */
private fun previewLine(context: Context, m: ChatMessage, me: String?): String {
    var words = unmarked(m.parts.filterIsInstance<PartText>().joinToString("\n\n") { it.text })
    if (words.isEmpty()) {
        words = when {
            m.parts.any { it is PartCard } -> context.getString(R.string.asked_question)
            !m.error.isNullOrBlank() -> context.getString(R.string.error_line, m.error!!.trim())
            else -> m.parts.filterIsInstance<PartFile>().firstOrNull()?.name.orEmpty()
        }
    }
    return if (me != null && (m.author as? AuthorPerson)?.id == me) context.getString(R.string.you_line, words) else words
}

private fun LazyGridScope.wide(key: String, content: @Composable () -> Unit) = item(key, { GridItemSpan(maxLineSpan) }) { content() }

/** The person's bots: who waits for an answer first, the pinned faces, the group chats, then the rest by section. */
@Composable
fun ColumnScope.BotListScreen(phone: Phone, session: Session, state: ChatState) {
    var searching by rememberSaveable { mutableStateOf(false) }
    var query by rememberSaveable { mutableStateOf("") }
    val list = remember(state.bots, state.places, state.cards, state.chats, state.groups, state.me, query) { state.sections(query) }
    val groupChats = remember(state.chats, state.latest, query) {
        state.groupChats.filter { query.isBlank() || it.title.contains(query.trim(), ignoreCase = true) }.sortedByDescending { state.latest[it.id]?.createdAt ?: 0 }
    }
    val waitingChats = groupChats.filter { state.waits(it.id) }
    val empty = list.waiting.isEmpty() && list.pinned.isEmpty() && list.sections.isEmpty() && groupChats.isEmpty()

    Row(Modifier.fillMaxWidth().heightIn(min = 56.dp).padding(start = 16.dp, end = 4.dp), verticalAlignment = Alignment.CenterVertically) {
        if (searching) {
            Box(Modifier.weight(1f)) { Field(query, { query = it }, stringResource(R.string.list_search)) }
            IconButton(Glyph.X, stringResource(R.string.close)) {
                searching = false
                query = ""
            }
        } else {
            Say("OpenRustBot", 22.sp, weight = FontWeight.SemiBold, modifier = Modifier.weight(1f))
            IconButton(Glyph.Search, stringResource(R.string.search)) { searching = true }
        }
    }
    state.needsNewerApp(com.openrustbot.phone.BuildConfig.VERSION_NAME)?.let { Warning(stringResource(R.string.needs_newer, it)) }

    LazyVerticalGrid(GridCells.Adaptive(104.dp), Modifier.weight(1f).fillMaxWidth(), contentPadding = PaddingValues(start = 8.dp, end = 8.dp, bottom = 16.dp)) {
        // The list stays by its first line on screen. This one is always there, so at the top it stays at the top.
        wide("top") { Spacer(Modifier.height(1.dp)) }
        if (empty && session.opened && (state.caughtUp || query.isNotEmpty())) {
            wide("none") {
                Say(stringResource(if (query.isBlank()) R.string.list_no_bots else R.string.list_no_match), 16.sp, palette.mutedText, align = TextAlign.Center, modifier = Modifier.fillMaxWidth().padding(48.dp))
            }
        } else if (empty && !state.caughtUp) {
            wide("loading") { Box(Modifier.fillMaxWidth().padding(64.dp), Alignment.Center) { Spinner() } }
        }
        if (list.waiting.isNotEmpty() || waitingChats.isNotEmpty()) {
            wide("waiting") { ListHeading(stringResource(R.string.list_waiting), Modifier.padding(8.dp, 12.dp, 8.dp, 4.dp)) }
            items(list.waiting, { "b-${it.id}" }, { GridItemSpan(maxLineSpan) }) { BotRow(phone, state, it) }
            items(waitingChats, { "c-${it.id}" }, { GridItemSpan(maxLineSpan) }) { GroupRow(phone, state, it) }
        }
        items(list.pinned, { "b-${it.id}" }, { if (list.pinned.size == 1) GridItemSpan(maxLineSpan) else GridItemSpan(1) }) { PinnedFace(phone, state, it) }
        val others = groupChats - waitingChats.toSet()
        if (others.isNotEmpty()) {
            wide("groups") { ListHeading(stringResource(R.string.list_group_chats), Modifier.padding(8.dp, 16.dp, 8.dp, 4.dp)) }
            items(others, { "c-${it.id}" }, { GridItemSpan(maxLineSpan) }) { GroupRow(phone, state, it) }
        }
        for ((section, bots) in list.sections) {
            wide("s-${(section as? ListSection.InGroup)?.group?.id ?: section}") {
                val name = when (section) {
                    is ListSection.InGroup -> section.group.name
                    ListSection.Own -> stringResource(R.string.list_private)
                    ListSection.Shared -> stringResource(R.string.list_shared)
                }
                ListHeading(name, Modifier.padding(8.dp, 16.dp, 8.dp, 4.dp))
            }
            items(bots, { "b-${it.id}" }, { GridItemSpan(maxLineSpan) }) { BotRow(phone, state, it) }
        }
    }
    PersonBar(phone, session, state)
}

@Composable
private fun Warning(text: String) {
    Row(Modifier.fillMaxWidth().padding(12.dp).background(palette.muted, RoundedCornerShape(12.dp)).padding(12.dp), Arrangement.spacedBy(10.dp)) {
        GlyphIcon(Glyph.TriangleAlert, 20.dp, palette.amber)
        Say(text, 15.sp)
    }
}

private fun ChatState.running(bot: String) = chats.any { it.bot == bot && it.group == null && it.runningTurn != null }

private fun ChatState.hasNew(bot: String) = chats.any { it.bot == bot && it.group == null && it.id in unread }

@Composable
private fun BotRow(phone: Phone, state: ChatState, bot: Bot) {
    val last = state.listedChats(bot.id, System.currentTimeMillis()).firstOrNull()?.let { state.latest[it.id] }
    ListRow(bot.name, last?.let { previewLine(LocalContext.current, it, state.me) } ?: bot.description.orEmpty(), last?.createdAt, state.hasNew(bot.id), { phone.openBot(bot.id) }) {
        Box {
            BotAvatar(bot, 48.dp)
            if (state.running(bot.id)) FaceDot(palette.success, Alignment.BottomEnd, stringResource(R.string.doing_working))
        }
    }
}

@Composable
private fun GroupRow(phone: Phone, state: ChatState, chat: Chat) {
    val last = state.latest[chat.id]
    ListRow(chat.title, last?.let { previewLine(LocalContext.current, it, state.me) }.orEmpty(), last?.createdAt, chat.id in state.unread, { phone.show(Page.Chat(chat.id)) }) {
        Box {
            GroupFace(chat.group?.bots.orEmpty(), 48.dp)
            if (chat.runningTurn != null) FaceDot(palette.success, Alignment.BottomEnd, stringResource(R.string.doing_working))
        }
    }
}

@Composable
private fun ListRow(title: String, line: String, at: Long?, new: Boolean, press: () -> Unit, face: @Composable () -> Unit) {
    val context = LocalContext.current
    Row(
        Modifier.fillMaxWidth().clip(RoundedCornerShape(14.dp)).clickable(onClick = press).heightIn(min = 68.dp).padding(8.dp),
        Arrangement.spacedBy(12.dp), Alignment.CenterVertically,
    ) {
        face()
        Column(Modifier.weight(1f)) {
            Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(8.dp), Alignment.CenterVertically) {
                Say(title, 17.sp, weight = FontWeight.SemiBold, lines = 1, modifier = Modifier.weight(1f))
                if (at != null) Say(shortTime(context, at), 13.sp, if (new) palette.foreground else palette.mutedText, lines = 1)
            }
            Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(8.dp), Alignment.CenterVertically) {
                Say(line, 16.sp, if (new) palette.foreground else palette.mutedText, lines = 1, modifier = Modifier.weight(1f))
                if (new) NewDot()
            }
        }
    }
}

@Composable
private fun NewDot() = Box(Modifier.size(10.dp).background(palette.unread, CircleShape))

@Composable
private fun PinnedFace(phone: Phone, state: ChatState, bot: Bot) {
    Column(Modifier.fillMaxWidth().clip(RoundedCornerShape(16.dp)).clickable { phone.openBot(bot.id) }.padding(vertical = 10.dp, horizontal = 4.dp), horizontalAlignment = Alignment.CenterHorizontally) {
        Box {
            BotAvatar(bot, 80.dp)
            if (state.running(bot.id)) FaceDot(palette.success, Alignment.BottomEnd, stringResource(R.string.doing_working))
        }
        Spacer(Modifier.size(6.dp))
        Row(horizontalArrangement = Arrangement.spacedBy(5.dp), verticalAlignment = Alignment.CenterVertically) {
            if (state.hasNew(bot.id)) NewDot()
            Say(bot.name, 15.sp, weight = FontWeight.Medium, lines = 1, align = TextAlign.Center)
        }
    }
}

/** Who is signed in, and the server with whether it is reached; opens the settings. */
@Composable
private fun PersonBar(phone: Phone, session: Session, state: ChatState) {
    val name = session.me?.name.orEmpty()
    Row(
        Modifier.fillMaxWidth().clickable { phone.show(Page.Settings) }.heightIn(min = 60.dp).padding(horizontal = 16.dp, vertical = 8.dp),
        Arrangement.spacedBy(12.dp), Alignment.CenterVertically,
    ) {
        Box(Modifier.size(36.dp).background(palette.muted, CircleShape), Alignment.Center) {
            Say(name.split(' ').filter { it.isNotEmpty() }.let { words -> listOfNotNull(words.firstOrNull(), words.drop(1).lastOrNull()) }.joinToString("") { it.take(1).uppercase() }, 14.sp, weight = FontWeight.SemiBold, lines = 1)
        }
        Column(Modifier.weight(1f)) {
            Say(name.ifEmpty { session.server.name }, 16.sp, weight = FontWeight.Medium, lines = 1)
            Row(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically) {
                Box(Modifier.size(8.dp).background(if (state.connected) palette.success else palette.amber, CircleShape))
                Say(if (state.connected) session.server.place else stringResource(if (state.problem == null) R.string.connecting_to else R.string.unreachable), 13.sp, palette.mutedText, lines = 1)
            }
        }
        GlyphIcon(Glyph.Settings, 22.dp, palette.mutedText, stringResource(R.string.settings))
    }
}

/** A bot's own chats, the one written in last first. */
@Composable
fun ColumnScope.ChatsScreen(phone: Phone, state: ChatState, bot: String) {
    val context = LocalContext.current
    val name = state.bot(bot)?.name.orEmpty()
    val chats = remember(state.chats, state.latest, state.unread, state.routines) { state.listedChats(bot, System.currentTimeMillis()) }
    PageBar({ phone.back() }, stringResource(R.string.back), { Say(stringResource(R.string.chats), 18.sp, weight = FontWeight.SemiBold, lines = 1, modifier = Modifier.weight(1f)) }) {
        IconButton(Glyph.Plus, stringResource(R.string.new_chat)) { phone.newChat(bot) }
    }
    phone.session?.problems?.get(bot)?.let { Warning(it) }
    LazyColumn(Modifier.weight(1f).fillMaxWidth(), contentPadding = PaddingValues(8.dp)) {
        items(chats, { it.id }) { chat ->
            val last = state.latest[chat.id]
            ListRow(listOfNotNull(chat.icon, chat.title.ifBlank { name }).joinToString(" "), last?.let { previewLine(context, it, state.me) }.orEmpty(), last?.createdAt, chat.id in state.unread, { phone.show(Page.Chat(chat.id)) }) {}
        }
    }
}
