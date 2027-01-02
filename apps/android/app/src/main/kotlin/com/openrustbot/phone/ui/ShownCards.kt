package com.openrustbot.phone.ui

import androidx.compose.foundation.Canvas
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ExperimentalLayoutApi
import androidx.compose.foundation.layout.FlowRow
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.HorizontalDivider
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.drawscope.DrawScope
import androidx.compose.ui.graphics.drawscope.Stroke
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.res.stringResource
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.openrustbot.kit.Card
import com.openrustbot.kit.CardItem
import com.openrustbot.kit.CardSpec
import com.openrustbot.kit.CardSpecChart
import com.openrustbot.kit.CardSpecConnect
import com.openrustbot.kit.CardSpecItems
import com.openrustbot.kit.CardSpecPage
import com.openrustbot.kit.CardSpecStats
import com.openrustbot.kit.CardSpecStatus
import com.openrustbot.kit.CardSpecTimeline
import com.openrustbot.kit.CardStat
import com.openrustbot.kit.ChartKind
import com.openrustbot.kit.ChatState
import com.openrustbot.kit.StatusProgress
import com.openrustbot.kit.Trend
import com.openrustbot.phone.R
import com.openrustbot.phone.Session
import java.text.NumberFormat

/** What a card shows with nothing to answer on it. */
@Composable
fun Shown(session: Session, state: ChatState, card: Card, spec: CardSpec) {
    val context = LocalContext.current
    when (spec) {
        is CardSpecStatus -> Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            when (spec.progress) {
                StatusProgress.Done -> GlyphIcon(Glyph.CircleCheck, 22.dp, palette.success)
                StatusProgress.Failed -> GlyphIcon(Glyph.CircleX, 22.dp, palette.destructive)
                else -> Spinner()
            }
            Column(verticalArrangement = Arrangement.spacedBy(4.dp)) {
                Title(spec.title)
                spec.text?.takeIf { it.isNotBlank() }?.let { Say(it, 16.sp, palette.mutedText) }
            }
        }
        is CardSpecPage -> {
            Title(spec.title)
            SoftButton(stringResource(R.string.open_link), glyph = Glyph.Link2) { openWeb(context, session.server.credentials.url.trimEnd('/') + "/" + spec.link.trimStart('/')) }
        }
        is CardSpecConnect -> {
            Title(spec.name)
            Say(spec.why, 16.sp, palette.mutedText)
            if (spec.connected == true) GlyphIcon(Glyph.CircleCheck, 22.dp, palette.success)
        }
        is CardSpecStats -> {
            spec.title?.let { Title(it) }
            spec.stats.chunked(2).forEach { pair ->
                Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(12.dp)) {
                    pair.forEach { Stat(it, Modifier.weight(1f)) }
                    if (pair.size == 1 && spec.stats.size > 1) Box(Modifier.weight(1f))
                }
            }
        }
        is CardSpecTimeline -> {
            Title(spec.title)
            spec.day?.let { Say(it, 14.sp, palette.mutedText) }
            spec.events.forEach { e ->
                Row(Modifier.height(IntrinsicSize.Min), Arrangement.spacedBy(10.dp)) {
                    Column(Modifier.width(48.dp)) {
                        Say(e.start, 15.sp, weight = FontWeight.Medium)
                        e.end?.let { Say(it, 14.sp, palette.mutedText) }
                    }
                    Box(Modifier.width(4.dp).fillMaxHeight().background(palette.chart(e.color), CircleShape))
                    Column(Modifier.weight(1f).padding(bottom = 4.dp)) {
                        Say(e.label, 16.sp, weight = FontWeight.Medium)
                        e.detail?.let { Say(it, 14.sp, palette.mutedText) }
                    }
                }
            }
        }
        is CardSpecChart -> Chart(spec)
        is CardSpecItems -> Items(session, state, card, spec)
        else -> Say(stringResource(R.string.card_unknown), 15.sp, palette.mutedText)
    }
}

@Composable
private fun Title(text: String) = Say(text, 17.sp, weight = FontWeight.SemiBold)

@Composable
private fun Stat(stat: CardStat, modifier: Modifier) {
    Column(modifier) {
        Say(stat.label, 14.sp, palette.mutedText, lines = 2)
        Say(stat.value, 24.sp, weight = FontWeight.SemiBold, lines = 1)
        stat.delta?.let { delta ->
            Row(horizontalArrangement = Arrangement.spacedBy(4.dp), verticalAlignment = Alignment.CenterVertically) {
                // Up is not always good, so the arrow tells the way and no colour judges it.
                val way = when (stat.trend) {
                    Trend.Up -> Glyph.TrendingUp
                    Trend.Down -> Glyph.TrendingDown
                    Trend.Flat -> Glyph.MoveRight
                    else -> null
                }
                if (way != null) GlyphIcon(way, 16.dp, palette.mutedText)
                Say(delta, 14.sp, weight = FontWeight.Medium)
            }
        }
        stat.caption?.let { Say(it, 13.sp, palette.mutedText) }
    }
}

private fun number(value: Double, unit: String?): String =
    NumberFormat.getInstance().apply { maximumFractionDigits = 2 }.format(value) + (unit?.let { if (it == "%") it else " $it" } ?: "")

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun Chart(spec: CardSpecChart) {
    Title(spec.title)
    val p = palette
    val donut = spec.chart == ChartKind.Donut
    val said = spec.series.joinToString(". ") { s -> s.label + ": " + spec.labels.zip(s.values).filter { it.second != null }.joinToString { (l, v) -> "$l ${number(v!!, spec.unit)}" } }
    if (donut) {
        val slices = spec.series.firstOrNull() ?: return
        val values = slices.values.map { (it ?: 0.0).coerceAtLeast(0.0) }
        val all = values.sum()
        val colors = spec.labels.indices.map { p.chart(slices.colors?.getOrNull(it) ?: slices.color) }
        Row(horizontalArrangement = Arrangement.spacedBy(16.dp), verticalAlignment = Alignment.CenterVertically) {
            Canvas(Modifier.size(112.dp).semantics { contentDescription = said }) {
                var from = -90f
                val thick = 20.dp.toPx()
                values.zip(colors).forEach { (value, color) ->
                    val sweep = if (all > 0) (value / all * 360).toFloat() else 0f
                    // A thin gap keeps two slices of near colours apart.
                    drawArc(color, from + 1, (sweep - 2).coerceAtLeast(0.5f), false, Offset(thick / 2, thick / 2), Size(size.width - thick, size.height - thick), style = Stroke(thick))
                    from += sweep
                }
            }
            Column(Modifier.weight(1f), Arrangement.spacedBy(4.dp)) {
                spec.labels.forEachIndexed { i, label -> Key(colors[i], "$label · ${number(values.getOrElse(i) { 0.0 }, spec.unit)}") }
            }
        }
        return
    }
    val known = spec.series.flatMap { it.values }.filterNotNull()
    val top = maxOf(known.maxOrNull() ?: 0.0, 0.0)
    val low = minOf(known.minOrNull() ?: 0.0, 0.0)
    val span = (top - low).takeIf { it > 0 } ?: 1.0
    Say(number(top, spec.unit), 13.sp, p.mutedText)
    Canvas(Modifier.fillMaxWidth().height(150.dp).semantics { contentDescription = said }) {
        val y = { v: Double -> ((top - v) / span * size.height).toFloat() }
        drawLine(p.outline, Offset(0f, y(0.0)), Offset(size.width, y(0.0)), 1.dp.toPx())
        val step = size.width / spec.labels.size.coerceAtLeast(1)
        if (spec.chart == ChartKind.Line) spec.series.forEach { line(it.values, p.chart(it.color), step, y) } else bars(spec, p, step, y)
    }
    // As many of the labels as can be read side by side, the first always among them.
    val every = (spec.labels.size + 5) / 6
    Row(Modifier.fillMaxWidth()) {
        spec.labels.chunked(every.coerceAtLeast(1)).forEach { some ->
            Say(some.first(), 12.sp, p.mutedText, lines = 1, align = if (every > 1) TextAlign.Start else TextAlign.Center, modifier = Modifier.weight(some.size.toFloat()))
        }
    }
    if (spec.series.size > 1) FlowRow(horizontalArrangement = Arrangement.spacedBy(14.dp), verticalArrangement = Arrangement.spacedBy(4.dp)) { spec.series.forEach { Key(p.chart(it.color), it.label) } }
}

private fun DrawScope.bars(spec: CardSpecChart, p: Palette, step: Float, y: (Double) -> Float) {
    val group = step * 0.72f
    val width = group / spec.series.size.coerceAtLeast(1)
    spec.series.forEachIndexed { s, series ->
        series.values.take(spec.labels.size).forEachIndexed { i, value ->
            if (value == null) return@forEachIndexed
            val (above, below) = minOf(y(value), y(0.0)) to maxOf(y(value), y(0.0))
            drawRoundRect(p.chart(series.color), Offset(i * step + (step - group) / 2 + s * width, above), Size((width - 2).coerceAtLeast(1f), below - above), CornerRadius(minOf(4.dp.toPx(), width / 3)))
        }
    }
}

private fun DrawScope.line(values: List<Double?>, color: Color, step: Float, y: (Double) -> Float) {
    val path = Path()
    var pen = false
    values.forEachIndexed { i, value ->
        // Where there is no value the line is broken, not drawn through.
        if (value == null) {
            pen = false
            return@forEachIndexed
        }
        val at = Offset((i + 0.5f) * step, y(value))
        if (pen) path.lineTo(at.x, at.y) else path.moveTo(at.x, at.y)
        pen = true
        if (values.size <= 31) drawCircle(color, 2.5.dp.toPx(), at)
    }
    drawPath(path, color, style = Stroke(2.dp.toPx(), cap = StrokeCap.Round, join = StrokeJoin.Round))
}

@Composable
private fun Key(color: Color, label: String) {
    Row(horizontalArrangement = Arrangement.spacedBy(6.dp), verticalAlignment = Alignment.CenterVertically) {
        Box(Modifier.size(10.dp).background(color, CircleShape))
        Say(label, 14.sp, palette.mutedText)
    }
}

/** Things to choose among; a press says the choice in the chat as the person's own message. */
@Composable
private fun Items(session: Session, state: ChatState, card: Card, spec: CardSpecItems) {
    val context = LocalContext.current
    val waits = stringResource(R.string.card_waits)
    val say = { words: String ->
        // While a card waits a message would be taken as its answer.
        if (state.waitingCard != null) session.problems[card.chat] = waits else session.sendAlone(card.chat, words) { context.getString(R.string.not_sent, it) }
    }
    spec.title?.let { Title(it) }
    spec.items.forEachIndexed { i, item ->
        if (i > 0) HorizontalDivider(color = palette.border)
        Item(session, card.chat, item, say)
    }
    spec.total?.let { total ->
        HorizontalDivider(color = palette.border)
        Row(Modifier.fillMaxWidth(), Arrangement.spacedBy(8.dp)) {
            Column(Modifier.weight(1f)) {
                Say(total.label, 16.sp, palette.mutedText)
                total.note?.let { Say(it, 14.sp, palette.mutedText) }
            }
            Say(total.value, 17.sp, weight = FontWeight.SemiBold)
        }
    }
    Presses(spec.actions.orEmpty()) { action -> say(spec.title?.let { "$action: $it" } ?: action) }
}

@OptIn(ExperimentalLayoutApi::class)
@Composable
private fun Presses(words: List<String>, press: (String) -> Unit) {
    if (words.isEmpty()) return
    FlowRow(horizontalArrangement = Arrangement.spacedBy(8.dp), verticalArrangement = Arrangement.spacedBy(8.dp)) { words.forEach { w -> SoftButton(w) { press(w) } } }
}

@Composable
private fun Item(session: Session, chat: String, item: CardItem, say: (String) -> Unit) {
    val context = LocalContext.current
    val shown = picture(item.image?.let { "item ${session.server.id} $chat $it" }, 256) { session.api.chatFile(chat, item.image!!) }
    Column(verticalArrangement = Arrangement.spacedBy(8.dp)) {
        Row(horizontalArrangement = Arrangement.spacedBy(12.dp)) {
            if (shown != null) Image(shown, null, Modifier.size(64.dp).clip(RoundedCornerShape(12.dp)), contentScale = ContentScale.Crop)
            Column(Modifier.weight(1f)) {
                item.badge?.let { Say(it, 13.sp, palette.link, FontWeight.SemiBold) }
                Say(item.title, 16.sp, weight = FontWeight.SemiBold)
                item.subtitle?.let { Say(it, 14.sp, palette.mutedText) }
                item.rating?.let { Say("★ ${number(it, null)}", 14.sp, palette.mutedText) }
                item.lines?.forEach { Say(it, 14.sp, palette.mutedText) }
            }
            Column(horizontalAlignment = Alignment.End) {
                item.price?.let { Say(it, 16.sp, weight = FontWeight.SemiBold) }
                item.was?.let {
                    androidx.compose.material3.Text(it, color = palette.mutedText, fontSize = 14.sp, textDecoration = TextDecoration.LineThrough)
                }
            }
        }
        Presses(item.choices.orEmpty()) { say("${item.title} — $it") }
        Presses(item.actions.orEmpty()) { say("$it: ${item.title}") }
        item.link?.let { link -> SoftButton(stringResource(R.string.open_link), glyph = Glyph.Link2) { openWeb(context, link) } }
    }
}
