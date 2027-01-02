package com.openrustbot.phone.ui

import android.content.ClipData
import android.content.ClipboardManager
import android.text.format.Formatter
import androidx.compose.animation.core.RepeatMode
import androidx.compose.animation.core.animateFloat
import androidx.compose.animation.core.infiniteRepeatable
import androidx.compose.animation.core.rememberInfiniteTransition
import androidx.compose.animation.core.tween
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.combinedClickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxWithConstraints
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.openrustbot.kit.AuthorBot
import com.openrustbot.kit.AuthorPerson
import com.openrustbot.kit.AuthorSystem
import com.openrustbot.kit.ChatMessage
import com.openrustbot.kit.ChatState
import com.openrustbot.kit.Focus
import com.openrustbot.kit.LiveTurn
import com.openrustbot.kit.MessageStatus
import com.openrustbot.kit.Part
import com.openrustbot.kit.PartCard
import com.openrustbot.kit.PartFile
import com.openrustbot.kit.PartText
import com.openrustbot.kit.PartThought
import com.openrustbot.kit.PartTool
import com.openrustbot.kit.ServerError
import com.openrustbot.kit.ToolStatus
import com.openrustbot.phone.R
import com.openrustbot.phone.Session
import kotlinx.coroutines.launch

/** The colour of the open chat's bot, which the person's own bubbles wear. */
@Composable
fun ChatState.chatColor(): Color {
    val chat = openChat ?: return palette.brand
    val first = chat.group?.bots?.firstOrNull()
    val bot = bot(chat.bot)
    return remember(chat.bot, first, bot?.color, bot?.avatar) {
        val color = if (chat.group != null && first != null) botColor(first.id, first.color, first.avatar) else botColor(chat.bot, bot?.color, bot?.avatar)
        color.darkened(0.82)
    }
}

private val bubbleShape = RoundedCornerShape(24.dp)

/** One message. `steps` shows how the bot worked; `folds` is the turn's row with the button that opens that. */
@Composable
fun MessageView(session: Session, state: ChatState, m: ChatMessage, first: Boolean, pending: Boolean, steps: Boolean, folds: Boolean, fold: () -> Unit) {
    val own = (m.author as? AuthorPerson)?.let { pending || it.id == state.me } ?: false
    Column(
        Modifier.fillMaxWidth().padding(top = if (first) 12.dp else 4.dp).alpha(if (pending) 0.6f else 1f),
        Arrangement.spacedBy(6.dp), if (own) Alignment.End else Alignment.Start,
    ) {
        if (first) state.named(m)?.let { Say(it, 14.sp, palette.mutedText, FontWeight.SemiBold, 1, modifier = Modifier.padding(start = 8.dp)) }
        m.replyTo?.let { quoted ->
            Row(Modifier.widthIn(max = 280.dp).padding(horizontal = 8.dp), Arrangement.spacedBy(6.dp), Alignment.CenterVertically) {
                GlyphIcon(Glyph.Reply, 14.dp, palette.mutedText)
                Say(quoted.text, 14.sp, palette.mutedText, lines = 2)
            }
        }
        if (m.author is AuthorBot) {
            if (folds && Focus.hides(m.parts)) FoldButton(steps, fold)
            Parts(session, state, m.parts, steps, m)
        } else {
            val words = m.parts.filterIsInstance<PartText>().joinToString("\n\n") { it.text }
            if (words.isNotBlank()) {
                BoxWithConstraints(Modifier.fillMaxWidth(), if (own) Alignment.CenterEnd else Alignment.CenterStart) {
                    Pressable(session, m, words, Modifier.widthIn(max = maxWidth * 0.8f)) {
                        when {
                            m.author is AuthorSystem -> Say(words, 15.sp, palette.mutedText, modifier = Modifier.padding(horizontal = 8.dp))
                            own -> Say(words, chatSize, Color.White, modifier = Modifier.background(state.chatColor(), bubbleShape).padding(horizontal = 16.dp, vertical = 10.dp))
                            else -> Say(words, chatSize, modifier = Modifier.background(palette.muted, bubbleShape).padding(horizontal = 16.dp, vertical = 10.dp))
                        }
                    }
                }
            }
            m.parts.filterIsInstance<PartFile>().forEach { FileView(session, state.chat.orEmpty(), it) }
        }
        m.reaction?.let { Say(it, 18.sp, modifier = Modifier.padding(horizontal = 8.dp)) }
        Ending(session, state, m)
    }
}

/** Why the bot's answer ended before it was whole, and the way on. */
@Composable
private fun Ending(session: Session, state: ChatState, m: ChatMessage) {
    val why = when (m.status) {
        MessageStatus.Failed -> m.error?.trim()?.ifEmpty { null } ?: stringResource(R.string.failed)
        MessageStatus.Stopped -> stringResource(R.string.stopped)
        MessageStatus.Interrupted -> stringResource(R.string.interrupted)
        else -> return
    }
    Row(Modifier.padding(horizontal = 8.dp), Arrangement.spacedBy(8.dp), Alignment.CenterVertically) {
        if (m.status == MessageStatus.Failed) GlyphIcon(Glyph.TriangleAlert, 16.dp, palette.destructive)
        Say(why, 15.sp, if (m.status == MessageStatus.Failed) palette.destructive else palette.mutedText, modifier = Modifier.weight(1f, fill = false))
    }
    val chat = state.chat ?: return
    if (state.resumableTurn != null && m.id == state.messages.lastOrNull()?.id) {
        SoftButton(stringResource(R.string.go_on), glyph = Glyph.Play) { session.run(chat) { it.continueTurn(chat) } }
    }
}

@Composable
private fun FoldButton(open: Boolean, press: () -> Unit) {
    Row(Modifier.clip(RoundedCornerShape(10.dp)).clickable(onClick = press).heightIn(min = 40.dp).padding(horizontal = 8.dp), Arrangement.spacedBy(6.dp), Alignment.CenterVertically) {
        GlyphIcon(if (open) Glyph.ChevronUp else Glyph.ChevronDown, 16.dp, palette.mutedText)
        Say(stringResource(if (open) R.string.answer_only else R.string.whole_turn), 14.sp, palette.mutedText, FontWeight.Medium)
    }
}

/** A bot's words, cards and files in the order they came, and with `steps` what it did between them. */
@Composable
private fun Parts(session: Session, state: ChatState, parts: List<Part>, steps: Boolean, m: ChatMessage?) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    val chat = state.chat.orEmpty()

    /** A web address opens in the browser; another is a file the bot names, which the server gives. */
    fun open(link: String) {
        if (openWeb(context, link) || "://" in link) return
        val path = link.removePrefix("file:").substringBefore('#')
        scope.launch {
            try {
                openFile(context, path, null, session.api.chatFile(chat, path))
            } catch (e: ServerError) {
                session.problems[chat] = e.message.orEmpty()
            }
        }
    }

    for (part in parts) when (part) {
        is PartText -> if (part.text.isNotBlank()) {
            Pressable(session, m, part.text) {
                Box(Modifier.background(palette.bubble, bubbleShape).padding(horizontal = 20.dp, vertical = 16.dp)) { BotWords(part.text, ::open) }
            }
        }
        is PartCard -> state.cards[part.id]?.let { CardView(session, state, it) }
        is PartFile -> FileView(session, chat, part)
        is PartTool -> if (steps) StepLine(part)
        is PartThought -> if (steps && part.text.isNotBlank()) Say(part.text.trim(), 15.sp, palette.mutedText, modifier = Modifier.padding(horizontal = 8.dp))
        else -> Unit
    }
}

@Composable
private fun StepLine(tool: PartTool) {
    val failed = tool.status == ToolStatus.Failed
    Row(Modifier.padding(horizontal = 8.dp), Arrangement.spacedBy(8.dp)) {
        Box(Modifier.padding(top = 2.dp)) { GlyphIcon(if (failed) Glyph.CircleX else Glyph.Terminal, 16.dp, if (failed) palette.destructive else palette.mutedText) }
        Column {
            Say(tool.title?.trim()?.ifEmpty { null } ?: tool.name, 15.sp, palette.mutedText, lines = 3)
            tool.error?.takeIf { failed }?.let { Say(it, 14.sp, palette.destructive, lines = 4) }
        }
    }
}

/** The turn being written: what it has written since the last message, and what the bot is doing. */
@Composable
fun LiveView(session: Session, state: ChatState, live: LiveTurn, rest: List<Part>, steps: Boolean) {
    Column(Modifier.fillMaxWidth().padding(top = 12.dp), Arrangement.spacedBy(6.dp)) {
        Parts(session, state, rest, steps, null)
        // A card waiting for the person is what there is to do; the bot does nothing until it is answered.
        if (state.waitingCard == null) WorkingLine(state, live)
    }
}

@Composable
private fun WorkingLine(state: ChatState, live: LiveTurn) {
    val breath by rememberInfiniteTransition(label = "working").animateFloat(1f, 0.45f, infiniteRepeatable(tween(900), RepeatMode.Reverse), label = "breath")
    Row(Modifier.padding(vertical = 6.dp), Arrangement.spacedBy(12.dp), Alignment.CenterVertically) {
        val bot = state.bot(live.bot)
        val member = state.openChat?.group?.bots?.firstOrNull { it.id == live.bot }
        when {
            bot != null -> BotAvatar(bot, 28.dp)
            member != null -> BotAvatar(member.id, member.name, member.avatar, member.color, 28.dp)
            else -> Spinner()
        }
        Say(stringResource(doing(live)), 15.sp, palette.mutedText, modifier = Modifier.alpha(breath))
    }
}

/** What the turn is at, in a few words. The names are those the agents give their tools. */
private fun doing(live: LiveTurn): Int {
    if (live.summingUp) return R.string.doing_summing
    val tool = live.parts.takeIf { Focus.step(it) != null }?.filterIsInstance<PartTool>()?.lastOrNull()
    if (tool == null) return if ((live.parts.lastOrNull() as? PartText)?.text.isNullOrBlank()) R.string.doing_thinking else R.string.doing_writing
    val name = tool.name.lowercase()
    return when (name) {
        "read", "glob", "grep", "ls", "notebookread", "read_file", "list_dir", "list_directory", "view", "find", "search_files" -> R.string.doing_reading
        "edit", "multiedit", "write", "notebookedit", "apply_patch", "write_file", "edit_file", "create_file" -> R.string.doing_editing
        "bash", "bashoutput", "killshell", "shell", "exec_command", "local_shell", "run_command", "terminal" -> R.string.doing_command
        "websearch", "webfetch", "web_search", "web_fetch", "fetch" -> R.string.doing_web
        "todowrite", "update_plan", "exitplanmode" -> R.string.doing_planning
        else -> if (name.startsWith("mcp__")) R.string.doing_tools else R.string.doing_working
    }
}

/** What a long press on a message offers: its words copied, and for a bot's an answer to it. */
@Composable
private fun Pressable(session: Session, m: ChatMessage?, words: String, modifier: Modifier = Modifier, content: @Composable () -> Unit) {
    var menu by remember { mutableStateOf(false) }
    val context = LocalContext.current
    Box(modifier) {
        Box(Modifier.clip(bubbleShape).combinedClickable(onLongClickLabel = stringResource(R.string.more), onLongClick = { menu = true }, onClick = {}, indication = null, interactionSource = null)) { content() }
        DropdownMenu(menu, { menu = false }, containerColor = palette.card) {
            DropdownMenuItem({ Say(stringResource(R.string.copy)) }, {
                menu = false
                context.getSystemService(ClipboardManager::class.java).setPrimaryClip(ClipData.newPlainText(null, words))
            }, leadingIcon = { GlyphIcon(Glyph.Copy) })
            // An earlier piece of a turn is not a message the server knows by its id.
            if (m?.author is AuthorBot && '~' !in m.id) {
                DropdownMenuItem({ Say(stringResource(R.string.reply)) }, {
                    menu = false
                    session.replying[m.chat] = m
                }, leadingIcon = { GlyphIcon(Glyph.Reply) })
            }
        }
    }
}

/** A file of the chat: a picture is shown, anything else is a chip; a press opens it. */
@Composable
private fun FileView(session: Session, chat: String, file: PartFile) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var fetching by remember { mutableStateOf(false) }
    // One still on its way to the server has nothing to open yet.
    val here = file.id.isNotEmpty()

    fun open() {
        if (fetching) return
        fetching = true
        scope.launch {
            try {
                openFile(context, file.name, file.mime, session.api.download(file.id))
            } catch (e: ServerError) {
                session.problems[chat] = e.message.orEmpty()
            } finally {
                fetching = false
            }
        }
    }

    val shown = picture("file ${session.server.id} ${file.id}".takeIf { here && file.mime.startsWith("image/") }, 1024) { session.api.download(file.id) }
    if (shown != null) {
        Image(shown, file.name, Modifier.widthIn(max = 280.dp).heightIn(max = 320.dp).clip(RoundedCornerShape(16.dp)).clickable(onClick = ::open), contentScale = ContentScale.Fit)
    } else {
        FileChip(if (file.name.startsWith("voice-note")) stringResource(R.string.voice_note) else file.name, Formatter.formatShortFileSize(context, file.size), if (file.mime.startsWith("image/")) Glyph.Image else Glyph.File, fetching, if (here) ::open else null)
    }
}

@Composable
fun FileChip(name: String, detail: String, glyph: Glyph, busy: Boolean = false, press: (() -> Unit)? = null, width: Dp = 280.dp, end: @Composable () -> Unit = {}) {
    val shape = RoundedCornerShape(14.dp)
    Row(
        Modifier.widthIn(max = width).clip(shape).border(1.dp, palette.border, shape).then(if (press != null) Modifier.clickable(onClick = press) else Modifier).padding(6.dp),
        Arrangement.spacedBy(8.dp), Alignment.CenterVertically,
    ) {
        Box(Modifier.size(36.dp).background(palette.muted, RoundedCornerShape(9.dp)), Alignment.Center) { if (busy) Spinner() else GlyphIcon(glyph, 18.dp) }
        Column(Modifier.weight(1f, fill = false).padding(end = 6.dp)) {
            Say(name, 16.sp, lines = 1)
            Say(detail, 13.sp, palette.mutedText, lines = 1)
        }
        end()
    }
}
