package com.openrustbot.phone.ui

import androidx.compose.foundation.background
import androidx.compose.foundation.horizontalScroll
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.IntrinsicSize
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.fillMaxHeight
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.height
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.width
import androidx.compose.foundation.rememberScrollState
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.runtime.remember
import androidx.compose.ui.Modifier
import androidx.compose.ui.text.AnnotatedString
import androidx.compose.ui.text.LinkAnnotation
import androidx.compose.ui.text.SpanStyle
import androidx.compose.ui.text.TextLinkStyles
import androidx.compose.ui.text.buildAnnotatedString
import androidx.compose.ui.text.font.FontFamily
import androidx.compose.ui.text.font.FontStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.style.TextDecoration
import androidx.compose.ui.text.withStyle
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.openrustbot.kit.WordBlock
import com.openrustbot.kit.Words
import com.openrustbot.kit.wordBlocks

/** The size of a chat's words. */
val chatSize = 17.sp

private fun List<Words>.drawn(p: Palette, open: (String) -> Unit): AnnotatedString = buildAnnotatedString {
    for (run in this@drawn) {
        val style = SpanStyle(
            fontWeight = if (run.bold) FontWeight.SemiBold else null,
            fontStyle = if (run.italic) FontStyle.Italic else null,
            fontFamily = if (run.code) FontFamily.Monospace else null,
            fontSize = if (run.code) 15.sp else androidx.compose.ui.unit.TextUnit.Unspecified,
            textDecoration = if (run.struck) TextDecoration.LineThrough else null,
        )
        withStyle(style) {
            val link = run.link
            if (link == null) {
                append(run.text)
            } else {
                pushLink(LinkAnnotation.Clickable(link, TextLinkStyles(SpanStyle(p.link, textDecoration = TextDecoration.Underline))) { open(link) })
                append(run.text)
                pop()
            }
        }
    }
}

/** A bot's words as it wrote them in Markdown; a press on a link is given to `open`. */
@Composable
fun BotWords(text: String, open: (String) -> Unit) {
    val blocks = remember(text) { wordBlocks(text) }
    Column(verticalArrangement = Arrangement.spacedBy(12.dp)) {
        for (block in blocks) when (block) {
            is WordBlock.Said -> Spoken(block.words, open)
            is WordBlock.Code -> Box(Modifier.fillMaxWidth().background(palette.muted, RoundedCornerShape(12.dp)).horizontalScroll(rememberScrollState()).padding(12.dp)) {
                Text(block.text, color = palette.foreground, fontFamily = FontFamily.Monospace, fontSize = 14.sp, lineHeight = 20.sp)
            }
            is WordBlock.Quote -> Row(Modifier.height(IntrinsicSize.Min), Arrangement.spacedBy(10.dp)) {
                Box(Modifier.width(3.dp).fillMaxHeight().background(palette.outline, RoundedCornerShape(2.dp)))
                Spoken(block.words, open, muted = true)
            }
            is WordBlock.Table -> Table(block, open)
        }
    }
}

@Composable
private fun Spoken(words: List<Words>, open: (String) -> Unit, muted: Boolean = false, weight: FontWeight? = null, modifier: Modifier = Modifier) {
    val p = palette
    val drawn = remember(words, p) { words.drawn(p, open) }
    Text(drawn, modifier, if (muted) p.mutedText else p.foreground, fontSize = chatSize, lineHeight = chatSize * 1.4f, fontWeight = weight)
}

/** Up to three columns share the bubble's width; more keep room to read each, and scroll sideways. */
@Composable
private fun Table(table: WordBlock.Table, open: (String) -> Unit) {
    val wide = table.header.size > 3
    val widths = remember(table) {
        table.header.indices.map { i -> ((table.rows + listOf(table.header)).maxOf { row -> row[i].sumOf { it.text.length } } * 9).coerceIn(64, 220).dp }
    }

    @Composable
    fun line(cells: List<List<Words>>, weight: FontWeight?) = Row(Modifier.padding(vertical = 8.dp), Arrangement.spacedBy(16.dp)) {
        cells.forEachIndexed { i, cell -> Spoken(cell, open, weight = weight, modifier = if (wide) Modifier.width(widths[i]) else Modifier.weight(1f)) }
    }

    val across: Dp = widths.fold(0.dp) { all, w -> all + w + 16.dp } - 16.dp
    Column(if (wide) Modifier.horizontalScroll(rememberScrollState()).width(across) else Modifier.fillMaxWidth()) {
        line(table.header, FontWeight.SemiBold)
        for (row in table.rows) {
            HorizontalDivider(color = palette.outline)
            line(row, null)
        }
    }
}
