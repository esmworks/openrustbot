package com.openrustbot.phone.ui

import androidx.compose.foundation.BorderStroke
import androidx.compose.foundation.background
import androidx.compose.foundation.border
import androidx.compose.foundation.clickable
import androidx.compose.foundation.layout.Arrangement
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.Column
import androidx.compose.foundation.layout.ColumnScope
import androidx.compose.foundation.layout.Row
import androidx.compose.foundation.layout.RowScope
import androidx.compose.foundation.layout.fillMaxWidth
import androidx.compose.foundation.layout.heightIn
import androidx.compose.foundation.layout.padding
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.layout.widthIn
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.foundation.shape.RoundedCornerShape
import androidx.compose.foundation.text.BasicTextField
import androidx.compose.foundation.text.KeyboardActions
import androidx.compose.foundation.text.KeyboardOptions
import androidx.compose.material3.CircularProgressIndicator
import androidx.compose.material3.HorizontalDivider
import androidx.compose.material3.Icon
import androidx.compose.material3.Text
import androidx.compose.runtime.Composable
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.alpha
import androidx.compose.ui.draw.clip
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.SolidColor
import androidx.compose.ui.graphics.StrokeCap
import androidx.compose.ui.graphics.StrokeJoin
import androidx.compose.ui.graphics.vector.ImageVector
import androidx.compose.ui.graphics.vector.addPathNodes
import androidx.compose.ui.semantics.Role
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.semantics.heading
import androidx.compose.ui.semantics.semantics
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.text.input.PasswordVisualTransformation
import androidx.compose.ui.text.input.VisualTransformation
import androidx.compose.ui.text.style.TextAlign
import androidx.compose.ui.text.style.TextOverflow
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.TextUnit
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp

private val drawn = HashMap<Glyph, ImageVector>()

/** The icon's outline, read once. Drawn on the screen's thread only. */
private fun Glyph.vector() = drawn.getOrPut(this) {
    ImageVector.Builder(name, 24.dp, 24.dp, 24f, 24f).apply {
        for (d in outline) {
            addPath(addPathNodes(d), stroke = SolidColor(Color.Black), strokeLineWidth = 2f, strokeLineCap = StrokeCap.Round, strokeLineJoin = StrokeJoin.Round)
        }
    }.build()
}

/** An icon; `label` says what it means to who cannot see it, none when the words beside it do. */
@Composable
fun GlyphIcon(glyph: Glyph, size: Dp = 20.dp, tint: Color = palette.foreground, label: String? = null, modifier: Modifier = Modifier) {
    Icon(glyph.vector(), label, modifier.size(size), tint)
}

/** Words in the app's letters. */
@Composable
fun Say(
    text: String, size: TextUnit = 16.sp, color: Color = palette.foreground, weight: FontWeight? = null, lines: Int = Int.MAX_VALUE,
    align: TextAlign? = null, modifier: Modifier = Modifier,
) {
    Text(text, modifier, color, fontSize = size, fontWeight = weight, lineHeight = size * 1.35f, maxLines = lines, overflow = TextOverflow.Ellipsis, textAlign = align)
}

/** A round button of one icon, as large to the finger as the system asks. */
@Composable
fun IconButton(glyph: Glyph, label: String, filled: Boolean = false, tint: Color = palette.foreground, enabled: Boolean = true, press: () -> Unit) {
    Box(
        Modifier.size(48.dp).padding(2.dp).clip(CircleShape).background(if (filled) palette.muted else Color.Transparent)
            .clickable(enabled, role = Role.Button, onClick = press).alpha(if (enabled) 1f else 0.5f),
        Alignment.Center,
    ) { GlyphIcon(glyph, 22.dp, tint, label) }
}

private val controlShape = RoundedCornerShape(12.dp)

/** The main button of a screen. */
@Composable
fun PrimaryButton(text: String, modifier: Modifier = Modifier, enabled: Boolean = true, busy: Boolean = false, press: () -> Unit) {
    Box(
        modifier.heightIn(min = 48.dp).alpha(if (enabled) 1f else 0.5f).clip(controlShape).background(palette.primary)
            .clickable(enabled && !busy, role = Role.Button, onClick = press).padding(horizontal = 16.dp, vertical = 10.dp),
        Alignment.Center,
    ) {
        if (busy) Spinner(palette.onPrimary) else Say(text, 17.sp, palette.onPrimary, FontWeight.SemiBold, align = TextAlign.Center)
    }
}

/** A quieter button, on a muted ground. */
@Composable
fun SoftButton(text: String, modifier: Modifier = Modifier, glyph: Glyph? = null, enabled: Boolean = true, press: () -> Unit) {
    Row(
        modifier.heightIn(min = 48.dp).alpha(if (enabled) 1f else 0.5f).clip(controlShape).background(palette.muted)
            .clickable(enabled, role = Role.Button, onClick = press).padding(horizontal = 16.dp, vertical = 10.dp),
        Arrangement.spacedBy(8.dp, Alignment.CenterHorizontally), Alignment.CenterVertically,
    ) {
        if (glyph != null) GlyphIcon(glyph, 18.dp)
        Say(text, 16.sp, weight = FontWeight.Medium, align = TextAlign.Center)
    }
}

/** A button that is only its words, under a screen's main one. */
@Composable
fun GhostButton(text: String, modifier: Modifier = Modifier, enabled: Boolean = true, press: () -> Unit) {
    Box(modifier.heightIn(min = 48.dp).clip(controlShape).clickable(enabled, role = Role.Button, onClick = press).padding(horizontal = 16.dp), Alignment.Center) {
        Say(text, 16.sp, palette.mutedText, FontWeight.Medium, align = TextAlign.Center)
    }
}

@Composable
fun Spinner(color: Color = palette.mutedText, size: Dp = 20.dp) = CircularProgressIndicator(Modifier.size(size), color, strokeWidth = 2.dp)

/** A framed field of a form. What is written in a `secret` one is not shown, nor learned by the keyboard. */
@Composable
fun Field(
    text: String, change: (String) -> Unit, label: String, modifier: Modifier = Modifier, hint: String = label, secret: Boolean = false, lines: IntRange = 1..1,
    keyboard: KeyboardOptions = KeyboardOptions.Default, actions: KeyboardActions = KeyboardActions.Default, ground: Color = palette.card,
) {
    val p = palette
    BasicTextField(
        text, change,
        modifier.fillMaxWidth().semantics { contentDescription = label },
        textStyle = TextStyle(p.foreground, 17.sp),
        keyboardOptions = keyboard, keyboardActions = actions,
        singleLine = lines.last == 1, minLines = lines.first, maxLines = lines.last,
        visualTransformation = if (secret) PasswordVisualTransformation() else VisualTransformation.None,
        cursorBrush = SolidColor(p.foreground),
    ) { field ->
        Box(Modifier.heightIn(min = 48.dp).background(ground, controlShape).border(1.dp, p.outline, controlShape).padding(horizontal = 14.dp, vertical = 12.dp), if (lines.first > 1) Alignment.TopStart else Alignment.CenterStart) {
            if (text.isEmpty()) Say(hint, 17.sp, p.mutedText, lines = 1)
            field()
        }
    }
}

/** A heading over a part of a list. */
@Composable
fun ListHeading(text: String, modifier: Modifier = Modifier) {
    Say(text, 14.sp, palette.mutedText, FontWeight.SemiBold, 1, modifier = modifier.semantics { heading() })
}

/** A section of a settings-like page: a title over a card of rows. */
@Composable
fun Section(title: String, rows: @Composable ColumnScope.() -> Unit) {
    Column(Modifier.fillMaxWidth().padding(bottom = 20.dp)) {
        ListHeading(title, Modifier.padding(start = 16.dp, bottom = 6.dp))
        Column(Modifier.fillMaxWidth().clip(RoundedCornerShape(16.dp)).background(palette.card).border(BorderStroke(1.dp, palette.border), RoundedCornerShape(16.dp)), content = rows)
    }
}

/** One row of a section. */
@Composable
fun SectionRow(text: String, detail: String? = null, glyph: Glyph? = null, color: Color = palette.foreground, press: (() -> Unit)? = null, end: @Composable RowScope.() -> Unit = {}) {
    Row(
        Modifier.fillMaxWidth().then(if (press != null) Modifier.clickable(onClick = press) else Modifier).heightIn(min = 56.dp).padding(horizontal = 16.dp, vertical = 10.dp),
        Arrangement.spacedBy(12.dp), Alignment.CenterVertically,
    ) {
        if (glyph != null) GlyphIcon(glyph, 22.dp, color)
        Column(Modifier.weight(1f)) {
            Say(text, 17.sp, color)
            if (detail != null) Say(detail, 14.sp, palette.mutedText)
        }
        end()
    }
}

@Composable
fun RowLine() = HorizontalDivider(Modifier.padding(start = 16.dp), 1.dp, palette.border)

/** The bar over a page: back, its title, and what it offers. */
@Composable
fun PageBar(back: () -> Unit, backLabel: String, title: @Composable RowScope.() -> Unit, end: @Composable RowScope.() -> Unit = {}) {
    Row(Modifier.fillMaxWidth().padding(horizontal = 4.dp).heightIn(min = 56.dp), verticalAlignment = Alignment.CenterVertically) {
        IconButton(Glyph.ChevronLeft, backLabel, press = back)
        title()
        end()
    }
}

/** A page as wide as reads well on a tablet too. */
fun Modifier.pageWidth() = this.widthIn(max = 720.dp)
