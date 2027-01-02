package com.openrustbot.phone.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.DatePicker
import androidx.compose.material3.DatePickerDialog
import androidx.compose.material3.DropdownMenu
import androidx.compose.material3.DropdownMenuItem
import androidx.compose.material3.ExperimentalMaterial3Api
import androidx.compose.material3.Switch
import androidx.compose.material3.TextButton
import androidx.compose.material3.rememberDatePickerState
import androidx.compose.runtime.Composable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.rememberCoroutineScope
import androidx.compose.runtime.setValue
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.KeyboardType
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.openrustbot.kit.Api
import com.openrustbot.kit.Card
import com.openrustbot.kit.CardAnswers
import com.openrustbot.kit.CardQuestion
import com.openrustbot.kit.CardSpecForm
import com.openrustbot.kit.CardSpecQuestion
import com.openrustbot.kit.CardState
import com.openrustbot.kit.CardValue
import com.openrustbot.kit.ChatState
import com.openrustbot.kit.FieldKind
import com.openrustbot.kit.FormField
import com.openrustbot.kit.ServerError
import com.openrustbot.kit.othersToAnswer
import com.openrustbot.kit.secretQuestion
import com.openrustbot.kit.single
import com.openrustbot.kit.start
import com.openrustbot.kit.sum
import com.openrustbot.kit.values
import com.openrustbot.phone.R
import com.openrustbot.phone.Session
import kotlinx.coroutines.launch
import java.text.NumberFormat
import java.time.Instant
import java.time.LocalDate
import java.time.ZoneOffset
import java.time.format.DateTimeFormatter
import java.time.format.FormatStyle

/** A card: the frame around what the bot asks or shows. */
@Composable
fun CardView(session: Session, state: ChatState, card: Card) {
    val waiting = card.state == CardState.Pending
    val shape = RoundedCornerShape(20.dp)
    Column(
        Modifier.fillMaxWidth().background(palette.card, shape).border(1.dp, if (waiting) palette.brand.copy(alpha = 0.3f) else palette.border, shape).padding(16.dp),
        Arrangement.spacedBy(12.dp),
    ) {
        when (val spec = card.spec) {
            is CardSpecQuestion, is CardSpecForm -> Asked(session, state, card)
            else -> Shown(session, state, card, spec)
        }
    }
}

@Composable
private fun Asked(session: Session, state: ChatState, card: Card) {
    val scope = rememberCoroutineScope()
    val waiting = card.state == CardState.Pending
    val others = state.othersToAnswer(card) != null
    // What the store keeps has no secrets in it; those are held here only, until they are sent.
    var answers by remember(card.id) { mutableStateOf(state.cardAnswers[card.id] ?: CardAnswers()) }
    var busy by remember(card.id) { mutableStateOf(false) }
    val open = waiting && !others

    fun change(now: CardAnswers) {
        answers = now
        session.store.keepAnswers(card, now)
    }

    fun send(work: suspend (Api) -> Card) {
        if (busy) return
        busy = true
        scope.launch {
            try {
                session.store.putCard(work(session.api))
                session.problems.remove(card.chat)
            } catch (e: ServerError) {
                session.problems[card.chat] = e.message.orEmpty()
            } finally {
                busy = false
            }
        }
    }

    card.review?.takeIf { waiting && it.isNotBlank() }?.let { Note(Glyph.TriangleAlert, it) }
    val single = card.spec.single
    when (val spec = card.spec) {
        is CardSpecQuestion -> spec.questions.forEach { q ->
            Question(q, card, answers, open && !busy) { now, option ->
                // One question with one answer is done with the press.
                if (single != null && option != null) send { it.answerCard(card.id, listOf(CardValue(q.id, listOf(option)))) } else change(now)
            }
        }
        is CardSpecForm -> {
            Say(spec.title, 17.sp, weight = FontWeight.SemiBold)
            spec.fields.forEach { f -> FormRow(f, answers.written[f.id] ?: given(card, f.id) ?: f.start, open && !busy) { change(answers.copy(written = answers.written + (f.id to it))) } }
            spec.total?.let { total ->
                val all = sum(spec.fields.filter { it.id in total.of }.map { answers.written[it.id] ?: given(card, it.id) ?: it.start })
                Row(Modifier.fillMaxWidth()) {
                    Say(total.label, 16.sp, palette.mutedText, modifier = Modifier.weight(1f))
                    Say(NumberFormat.getInstance().format(all), 16.sp, weight = FontWeight.SemiBold)
                }
            }
        }
        else -> Unit
    }

    when {
        open -> Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(8.dp), Alignment.CenterVertically) {
            if (single == null) {
                val label = (card.spec as? CardSpecForm)?.submit?.ifBlank { null } ?: stringResource(R.string.send)
                PrimaryButton(label, enabled = ready(card, answers), busy = busy) { send { it.answerCard(card.id, card.spec.values(answers)) } }
            }
            GhostButton(stringResource(R.string.skip), enabled = !busy) { send { it.skipCard(card.id) } }
            if (busy && single != null) Spinner()
        }
        waiting -> Say(stringResource(R.string.owner_answers), 15.sp, palette.mutedText)
        card.state == CardState.Skipped -> Say(stringResource(R.string.skipped), 15.sp, palette.mutedText)
        card.state == CardState.Expired -> Say(stringResource(R.string.expired), 15.sp, palette.mutedText)
        else -> card.answer?.text?.let { Say(stringResource(R.string.answered_in_chat, it), 15.sp, palette.mutedText) }
    }
}

/** What an answered card was given for the question or field. */
private fun given(card: Card, id: String) = card.answer?.values?.firstOrNull { it.id == id }?.values?.joinToString(", ")

/** Every question is answered, and every field that must be filled is. */
private fun ready(card: Card, answers: CardAnswers) = when (val spec = card.spec) {
    is CardSpecQuestion -> spec.questions.all { q -> if (q.options.isNullOrEmpty()) !answers.written[q.id].isNullOrBlank() else !answers.chosen[q.id].isNullOrEmpty() }
    is CardSpecForm -> spec.fields.all { it.required != true || (answers.written[it.id] ?: it.start).isNotBlank() }
    else -> false
}

@Composable
private fun Question(q: CardQuestion, card: Card, answers: CardAnswers, enabled: Boolean, answer: (CardAnswers, String?) -> Unit) {
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Say(q.question, 17.sp, weight = FontWeight.SemiBold)
        q.detail?.takeIf { it.isNotBlank() }?.let { BotWords(it) {} }
        val options = q.options.orEmpty()
        val waiting = card.state == CardState.Pending
        when {
            options.isNotEmpty() -> {
                val chosen = if (waiting) answers.chosen[q.id].orEmpty() else card.answer?.values?.firstOrNull { it.id == q.id }?.values.orEmpty().toSet()
                options.forEach { option ->
                    val on = option.id in chosen
                    Row(
                        Modifier.fillMaxWidth().clip(RoundedCornerShape(12.dp)).background(if (on) palette.brand.copy(alpha = 0.12f) else palette.muted)
                            .clickable(enabled, role = if (q.multiple == true) Role.Checkbox else Role.RadioButton) {
                                val now = when {
                                    q.multiple != true -> setOf(option.id)
                                    on -> chosen - option.id
                                    else -> chosen + option.id
                                }
                                answer(answers.copy(chosen = answers.chosen + (q.id to now)), option.id.takeIf { q.multiple != true })
                            }.heightIn(min = 48.dp).padding(horizontal = 12.dp, vertical = 10.dp),
                        Arrangement.spacedBy(10.dp), Alignment.CenterVertically,
                    ) {
                        GlyphIcon(if (on) Glyph.CircleCheck else Glyph.Circle, 20.dp, if (on) palette.brand else palette.mutedText)
                        Column(Modifier.weight(1f)) {
                            Say(option.label, 16.sp, weight = FontWeight.Medium)
                            option.description?.takeIf { it.isNotBlank() }?.let { Say(it, 14.sp, palette.mutedText) }
                        }
                    }
                }
            }
            card.secretQuestion != null -> if (waiting) Say(stringResource(R.string.secret_question), 15.sp, palette.mutedText)
            waiting -> Field(
                answers.written[q.id].orEmpty(), { if (enabled) answer(answers.copy(written = answers.written + (q.id to it)), null) }, q.question,
                hint = stringResource(R.string.answer), secret = q.secret == true, lines = if (q.secret == true) 1..1 else 1..6,
            )
            else -> given(card, q.id)?.takeIf { it.isNotBlank() }?.let { Say(it, 16.sp, palette.mutedText) }
        }
    }
}

@Composable
private fun FormRow(f: FormField, value: String, enabled: Boolean, change: (String) -> Unit) {
    val label = if (f.required == true) "${f.label} *" else f.label
    when (f.kind) {
        FieldKind.Checkbox -> Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
            Say(label, 16.sp, modifier = Modifier.weight(1f))
            Switch(value == "yes", { change(if (it) "yes" else "no") }, enabled = enabled)
        }
        FieldKind.Counter -> Row(Modifier.fillMaxWidth(), verticalAlignment = Alignment.CenterVertically) {
            val n = value.toLongOrNull() ?: 0
            Say(label, 16.sp, modifier = Modifier.weight(1f))
            CountButton("−", enabled && n > (f.min ?: 0)) { change((n - 1).toString()) }
            Say("$n", 17.sp, weight = FontWeight.SemiBold, modifier = Modifier.padding(horizontal = 12.dp))
            CountButton("+", enabled && n < (f.max ?: Long.MAX_VALUE)) { change((n + 1).toString()) }
        }
        else -> Column(verticalArrangement = Arrangement.spacedBy(6.dp)) {
            Say(label, 15.sp, palette.mutedText)
            when {
                // A secret's value never comes back from the server.
                !enabled -> Say(if (f.secret == true) "••••••" else if (f.kind == FieldKind.Date) written(value) else value.ifBlank { "–" }, 16.sp)
                f.kind == FieldKind.Select -> Select(f, value, change)
                f.kind == FieldKind.Date -> DateField(f, value, change)
                else -> Field(
                    value, change, f.label, hint = f.placeholder.orEmpty(), secret = f.secret == true, lines = if (f.kind == FieldKind.Textarea) 3..8 else 1..1,
                    keyboard = when {
                        f.secret == true -> KeyboardOptions(autoCorrectEnabled = false, keyboardType = KeyboardType.Password)
                        f.kind == FieldKind.Number -> KeyboardOptions(keyboardType = KeyboardType.Decimal)
                        else -> KeyboardOptions.Default
                    },
                )
            }
        }
    }
}

@Composable
private fun CountButton(mark: String, enabled: Boolean, press: () -> Unit) {
    Box(Modifier.size(44.dp).clip(RoundedCornerShape(12.dp)).background(palette.muted).clickable(enabled, role = Role.Button, onClick = press), Alignment.Center) {
        Say(mark, 20.sp, if (enabled) palette.foreground else palette.mutedText)
    }
}

/** A field whose value is picked rather than written. */
@Composable
private fun Picker(words: String, glyph: Glyph, press: () -> Unit) {
    val shape = RoundedCornerShape(12.dp)
    Row(
        Modifier.fillMaxWidth().clip(shape).border(1.dp, palette.outline, shape).clickable(role = Role.DropdownList, onClick = press).heightIn(min = 48.dp).padding(horizontal = 14.dp),
        verticalAlignment = Alignment.CenterVertically,
    ) {
        Say(words.ifEmpty { stringResource(R.string.choose) }, 17.sp, if (words.isEmpty()) palette.mutedText else palette.foreground, lines = 1, modifier = Modifier.weight(1f))
        GlyphIcon(glyph, 18.dp, palette.mutedText)
    }
}

@Composable
private fun Select(f: FormField, value: String, change: (String) -> Unit) {
    var open by remember { mutableStateOf(false) }
    Box {
        Picker(value, Glyph.ChevronDown) { open = true }
        DropdownMenu(open, { open = false }, containerColor = palette.card) {
            f.options.orEmpty().forEach { option ->
                DropdownMenuItem({ Say(option) }, {
                    open = false
                    change(option)
                }, trailingIcon = { if (option == value) GlyphIcon(Glyph.Check, 18.dp) })
            }
        }
    }
}

private fun day(iso: String): LocalDate? = runCatching { LocalDate.parse(iso) }.getOrNull()

/** A day as the person's language writes it. */
private fun written(iso: String) = day(iso)?.format(DateTimeFormatter.ofLocalizedDate(FormatStyle.MEDIUM)) ?: iso

@OptIn(ExperimentalMaterial3Api::class)
@Composable
private fun DateField(f: FormField, value: String, change: (String) -> Unit) {
    var open by remember(f.id) { mutableStateOf(false) }
    Picker(written(value), Glyph.Clock) { open = true }
    if (!open) return
    // The calendar counts days from midnight in Greenwich, whatever the phone's own hour is.
    val picked = rememberDatePickerState((day(value) ?: LocalDate.now()).atStartOfDay(ZoneOffset.UTC).toInstant().toEpochMilli())
    DatePickerDialog(
        onDismissRequest = { open = false },
        confirmButton = {
            TextButton({
                open = false
                picked.selectedDateMillis?.let { change(Instant.ofEpochMilli(it).atZone(ZoneOffset.UTC).toLocalDate().toString()) }
            }) { Say(stringResource(R.string.choose), 16.sp, weight = FontWeight.SemiBold) }
        },
        dismissButton = { TextButton({ open = false }) { Say(stringResource(R.string.cancel), 16.sp) } },
    ) { DatePicker(picked) }
}

@Composable
fun Note(glyph: Glyph, text: String) {
    Row(Modifier.fillMaxWidth().background(palette.amber.copy(alpha = 0.12f), RoundedCornerShape(12.dp)).padding(12.dp), Arrangement.spacedBy(8.dp)) {
        GlyphIcon(glyph, 18.dp, palette.amber)
        Say(text, 15.sp)
    }
}
