package com.openrustbot.phone.ui

import android.text.format.Formatter
import androidx.activity.compose.rememberLauncherForActivityResult
import androidx.activity.result.PickVisualMediaRequest
import androidx.activity.result.contract.ActivityResultContracts
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.runtime.Composable
import androidx.compose.runtime.DisposableEffect
import androidx.compose.runtime.LaunchedEffect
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
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextRange
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.input.KeyboardCapitalization
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.text.input.TextFieldValue
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import androidx.lifecycle.Lifecycle
import androidx.lifecycle.compose.LifecycleEventEffect
import com.openrustbot.kit.CardValue
import com.openrustbot.kit.ChatState
import com.openrustbot.kit.PartText
import com.openrustbot.kit.ServerError
import com.openrustbot.kit.othersToAnswer
import com.openrustbot.kit.secretQuestion
import com.openrustbot.kit.unmarked
import com.openrustbot.phone.R
import com.openrustbot.phone.Session
import kotlinx.coroutines.launch

/** The field to write in, over it what goes with the message, and the short answers the bot offered. */
@Composable
fun Composer(session: Session, state: ChatState, chat: String) {
    val context = LocalContext.current
    val notSent = { why: String -> context.getString(R.string.not_sent, why) }
    val asked = state.waitingCard?.takeIf { it.secretQuestion != null && state.othersToAnswer(it) == null }

    Column(Modifier.fillMaxWidth().padding(horizontal = 12.dp, vertical = 8.dp), Arrangement.spacedBy(8.dp)) {
        session.problems[chat]?.let { why ->
            Row(Modifier.fillMaxWidth().background(palette.muted, RoundedCornerShape(12.dp)).padding(start = 12.dp), Arrangement.spacedBy(8.dp), Alignment.CenterVertically) {
                GlyphIcon(Glyph.TriangleAlert, 18.dp, palette.destructive)
                Say(why, 15.sp, lines = 4, modifier = Modifier.weight(1f).padding(vertical = 8.dp))
                IconButton(Glyph.X, stringResource(R.string.close)) { session.problems.remove(chat) }
            }
        }
        if (asked != null) {
            SecretField(session, chat, asked.id, asked.secretQuestion!!.id)
        } else {
            if (state.quickAnswers.isNotEmpty()) {
                Row(Modifier.horizontalScroll(rememberScrollState()), Arrangement.spacedBy(8.dp)) {
                    state.quickAnswers.forEach { words -> SoftButton(words) { session.sendAlone(chat, words, notSent) } }
                }
            }
            WordsField(session, state, chat, notSent)
        }
    }
}

@Composable
private fun WordsField(session: Session, state: ChatState, chat: String, notSent: (String) -> String) {
    val context = LocalContext.current
    val scope = rememberCoroutineScope()
    var draft by remember(chat) { mutableStateOf(TextFieldValue()) }
    val files = session.picked[chat].orEmpty()
    val answering = session.replying[chat]
    val canSend = draft.text.isNotBlank() || files.isNotEmpty()

    fun keep() {
        if (draft.text.isNotBlank()) session.store.keepDraft(chat, draft.text)
        draft = TextFieldValue()
    }
    // What is kept for the chat belongs in its field: words left here before, and ones that could not be sent.
    val kept = state.drafts[chat]
    LaunchedEffect(chat, kept) {
        if (kept.isNullOrEmpty()) return@LaunchedEffect
        val back = listOf(draft.text, session.store.takeDraft(chat)).filter { it.isNotBlank() }.joinToString("\n")
        draft = TextFieldValue(back, TextRange(back.length))
    }
    DisposableEffect(chat) { onDispose { keep() } }
    // The system may end the app once it is off the screen; what is kept is on the phone by then.
    LifecycleEventEffect(Lifecycle.Event.ON_STOP) { keep() }

    fun add(uris: List<android.net.Uri>) {
        scope.launch {
            for (uri in uris) try {
                session.picked[chat] = session.picked[chat].orEmpty() + pick(context, uri)
            } catch (e: Unpicked) {
                session.problems[chat] = e.message.orEmpty()
            }
        }
    }

    val pickFiles = rememberLauncherForActivityResult(ActivityResultContracts.GetMultipleContents(), ::add)
    val pickPhotos = rememberLauncherForActivityResult(ActivityResultContracts.PickMultipleVisualMedia(10), ::add)

    Column(Modifier.fillMaxWidth().background(palette.card, RoundedCornerShape(24.dp)).border(1.dp, palette.outline, RoundedCornerShape(24.dp))) {
        if (answering != null) {
            Row(Modifier.fillMaxWidth().padding(start = 16.dp), Arrangement.spacedBy(8.dp), Alignment.CenterVertically) {
                GlyphIcon(Glyph.Reply, 16.dp, palette.mutedText)
                Say(unmarked(answering.parts.filterIsInstance<PartText>().joinToString(" ") { it.text }), 14.sp, palette.mutedText, lines = 1, modifier = Modifier.weight(1f))
                IconButton(Glyph.X, stringResource(R.string.remove)) { session.replying.remove(chat) }
            }
        }
        if (files.isNotEmpty()) {
            Row(Modifier.horizontalScroll(rememberScrollState()).padding(start = 12.dp, top = 12.dp, end = 12.dp), Arrangement.spacedBy(8.dp)) {
                files.forEach { file ->
                    FileChip(file.name, Formatter.formatShortFileSize(context, file.data.size.toLong()), if (file.mime.startsWith("image/")) Glyph.Image else Glyph.File, width = 240.dp) {
                        IconButton(Glyph.X, stringResource(R.string.remove)) { session.picked[chat] = session.picked[chat].orEmpty() - file }
                    }
                }
            }
        }
        Row(Modifier.fillMaxWidth().padding(horizontal = 4.dp), verticalAlignment = Alignment.Bottom) {
            var menu by remember { mutableStateOf(false) }
            Box {
                IconButton(Glyph.Plus, stringResource(R.string.attach)) { menu = true }
                DropdownMenu(menu, { menu = false }, containerColor = palette.card) {
                    DropdownMenuItem({ Say(stringResource(R.string.photo)) }, {
                        menu = false
                        pickPhotos.launch(PickVisualMediaRequest(ActivityResultContracts.PickVisualMedia.ImageOnly))
                    }, leadingIcon = { GlyphIcon(Glyph.Image) })
                    DropdownMenuItem({ Say(stringResource(R.string.file)) }, {
                        menu = false
                        pickFiles.launch("*/*")
                    }, leadingIcon = { GlyphIcon(Glyph.File) })
                }
            }
            val hint = stringResource(R.string.message)
            BasicTextField(
                draft, { draft = it }, Modifier.weight(1f).semantics { contentDescription = hint },
                textStyle = TextStyle(palette.foreground, chatSize), maxLines = 6, cursorBrush = SolidColor(palette.foreground),
                keyboardOptions = KeyboardOptions(KeyboardCapitalization.Sentences),
            ) { field ->
                Box(Modifier.heightIn(min = 48.dp).padding(vertical = 12.dp, horizontal = 4.dp), Alignment.CenterStart) {
                    if (draft.text.isEmpty()) Say(hint, chatSize, palette.mutedText, lines = 1)
                    field()
                }
            }
            if (!canSend && state.live != null) {
                SendButton(Glyph.Square, stringResource(R.string.stop), palette.primary, palette.onPrimary) { session.run(chat) { it.stop(chat) } }
            } else {
                SendButton(Glyph.ArrowUp, stringResource(R.string.send), state.chatColor(), Color.White, canSend) {
                    session.send(chat, draft.text, notSent)
                    draft = TextFieldValue()
                }
            }
        }
    }
}

/**
 * The message field while the bot asks for a secret. It is a field of its own, so what is typed never becomes a draft or
 * a message, and is gone when the card is.
 */
@Composable
private fun SecretField(session: Session, chat: String, card: String, question: String) {
    val scope = rememberCoroutineScope()
    var secret by remember(card) { mutableStateOf("") }
    var busy by remember(card) { mutableStateOf(false) }
    Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(4.dp), Alignment.CenterVertically) {
        Box(Modifier.weight(1f)) {
            Field(secret, { secret = it }, stringResource(R.string.secret_answer), secret = true, keyboard = KeyboardOptions(autoCorrectEnabled = false, keyboardType = KeyboardType.Password))
        }
        SendButton(Glyph.ArrowUp, stringResource(R.string.send), palette.primary, palette.onPrimary, secret.isNotBlank() && !busy) {
            busy = true
            scope.launch {
                try {
                    session.store.putCard(session.api.answerCard(card, listOf(CardValue(question, listOf(secret.trim())))))
                    session.problems.remove(chat)
                } catch (e: ServerError) {
                    session.problems[chat] = e.message.orEmpty()
                } finally {
                    busy = false
                }
            }
        }
    }
}

@Composable
private fun SendButton(glyph: Glyph, label: String, ground: Color, tint: Color, enabled: Boolean = true, press: () -> Unit) {
    Box(
        Modifier.size(48.dp).clip(CircleShape).clickable(enabled, role = Role.Button, onClick = press).semantics { contentDescription = label }.padding(6.dp)
            .alpha(if (enabled) 1f else 0.4f).background(ground, CircleShape),
        Alignment.Center,
    ) { GlyphIcon(glyph, if (glyph == Glyph.Square) 15.dp else 20.dp, tint) }
}
