package com.openrustbot.phone.ui

import android.content.Context
import androidx.compose.foundation.isSystemInDarkTheme
import androidx.compose.material3.MaterialTheme
import androidx.compose.material3.ProvideTextStyle
import androidx.compose.material3.darkColorScheme
import androidx.compose.material3.lightColorScheme
import androidx.compose.runtime.Composable
import androidx.compose.runtime.CompositionLocalProvider
import androidx.compose.runtime.Immutable
import androidx.compose.runtime.ReadOnlyComposable
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.text.TextStyle
import androidx.compose.ui.unit.sp
import kotlin.math.cbrt
import kotlin.math.pow

/** The colours the app draws with, so the phone looks like the other OpenRustBot apps. */
@Immutable
class Palette(val dark: Boolean) {
    private fun pair(light: Long, dark: Long) = Color((if (this.dark) dark else light) or 0xFF000000)

    val background = pair(0xFAFAFA, 0x070707)
    /** The bot list's ground, a little darker than a page's. */
    val sidebar = pair(0xF5F5F5, 0x040404)
    val card = pair(0xFFFFFF, 0x121212)
    val muted = pair(0xF0F0F0, 0x1B1B1B)
    val border = pair(0xE1E1E1, 0x1D1D1D)
    val outline = pair(0xD0D0D0, 0x383838)
    /** A bot's answer. */
    val bubble = pair(0xF5F5F5, 0x161616)
    val foreground = pair(0x121212, 0xEEEEEE)
    val primary = pair(0x161616, 0xEEEEEE)
    val onPrimary = pair(0xFAFAFA, 0x0B0B0B)
    val mutedText = pair(0x636363, 0x8F8F8F)
    val brand = Color(0xFF4F6BED)
    /** Words in the brand's colour: lighter on the dark, where the colour itself is hard to read. */
    val link = pair(0x4F6BED, 0x8DA0F5)
    val destructive = pair(0xDC2626, 0xEF4444)
    val unread = Color(0xFF0EA5E9)
    val amber = pair(0xD97706, 0xF59E0B)
    val success = pair(0x059669, 0x34D399)

    /** A chart colour the server named, so a chart reads alike in every app. */
    fun chart(name: String): Color = when (name) {
        "orange" -> pair(0xEB6834, 0xD95926)
        "aqua" -> pair(0x1BAF7A, 0x199E70)
        "yellow" -> pair(0xEDA100, 0xC98500)
        "magenta" -> pair(0xE87BA4, 0xD55181)
        "green" -> pair(0x008300, 0x0CA30C)
        "violet" -> pair(0x6250D6, 0x9085E9)
        "red" -> pair(0xE34948, 0xE66767)
        else -> pair(0x2A78D6, 0x3987E5)
    }
}

private val light = Palette(false)
private val dark = Palette(true)
private val LocalPalette = staticCompositionLocalOf { light }

val palette: Palette
    @Composable @ReadOnlyComposable
    get() = LocalPalette.current

enum class Theme { System, Light, Dark }

/** How the app looks on this phone, kept on it. */
class Look(context: Context) {
    private val kept = context.getSharedPreferences("look", Context.MODE_PRIVATE)
    private var chosen by mutableStateOf(Theme.entries.firstOrNull { it.name == kept.getString("theme", null) } ?: Theme.System)

    var theme: Theme
        get() = chosen
        set(value) {
            chosen = value
            kept.edit().putString("theme", value.name).apply()
        }

    val isDark: Boolean
        @Composable get() = when (chosen) {
            Theme.System -> isSystemInDarkTheme()
            Theme.Light -> false
            Theme.Dark -> true
        }
}

@Composable
fun PhoneTheme(isDark: Boolean, content: @Composable () -> Unit) {
    val p = if (isDark) dark else light
    val scheme = if (isDark) darkColorScheme() else lightColorScheme()
    // The system's own parts, such as a menu or the calendar, in the app's colours.
    val colors = scheme.copy(
        primary = p.primary, onPrimary = p.onPrimary, background = p.background, onBackground = p.foreground,
        surface = p.card, onSurface = p.foreground, onSurfaceVariant = p.mutedText, outline = p.outline, outlineVariant = p.border,
        surfaceContainerLowest = p.card, surfaceContainerLow = p.card, surfaceContainer = p.card, surfaceContainerHigh = p.card, surfaceContainerHighest = p.muted,
        secondaryContainer = p.muted, onSecondaryContainer = p.foreground, error = p.destructive,
    )
    CompositionLocalProvider(LocalPalette provides p) { 
        // Words are as close as the phone's own apps set them; Material spreads them out.
        MaterialTheme(colorScheme = colors) { ProvideTextStyle(TextStyle(letterSpacing = 0.sp), content) }
     }
}

/** `#rrggbb`; none when it cannot be read. */
fun colorOf(hex: String?): Color? {
    val digits = hex?.trim()?.removePrefix("#")?.takeIf { it.length == 6 } ?: return null
    return digits.toLongOrNull(16)?.let { Color(it or 0xFF000000) }
}

/** Colours for a bot that has none of its own, picked by its id so it keeps the same one on every app. */
private val botColors = listOf("#2b8152", "#4f6bed", "#7c5cff", "#c026d3", "#e11d74", "#e5484d", "#f97316", "#d4a017", "#0d9488", "#0891b2", "#64748b").map { colorOf(it)!! }

/** A bot's colour: its figure's, whatever it was given before it had one, else its own, else one from its id. */
fun botColor(id: String, color: String?, avatar: String?): Color {
    figure(avatar)?.let { return colorOf(it.second)!! }
    colorOf(color)?.let { return it }
    val sum = id.encodeToByteArray().fold(0u) { all, b -> all * 31u + b.toUByte() }
    return botColors[(sum % botColors.size.toUInt()).toInt()]
}

/** The figure an avatar names and its colour, a retired one as the one that took its place. */
fun figure(avatar: String?): Pair<String, String>? {
    val id = avatar?.trim()?.takeIf { it.startsWith("object:") }?.removePrefix("object:") ?: return null
    val now = retiredFigures[id] ?: id
    return figures[now]?.let { now to it }
}

/**
 * A colour darkened toward black the way the eye sees it (in OKLab), keeping its hue: under white words it stays the
 * bot's own colour and still reads.
 */
fun Color.darkened(keep: Double): Color {
    fun linear(c: Float) = if (c <= 0.04045f) c / 12.92 else ((c + 0.055) / 1.055).pow(2.4)
    fun gamma(c: Double) = (if (c <= 0.0031308) 12.92 * c else 1.055 * c.pow(1 / 2.4) - 0.055).coerceIn(0.0, 1.0).toFloat()
    val (r, g, b) = Triple(linear(red), linear(green), linear(blue))
    // OKLab is linear in these roots, so keeping a share of the colour keeps that share of each.
    val l = (cbrt(0.4122214708 * r + 0.5363325363 * g + 0.0514459929 * b) * keep).pow(3)
    val m = (cbrt(0.2119034982 * r + 0.6806995451 * g + 0.1073969566 * b) * keep).pow(3)
    val s = (cbrt(0.0883024619 * r + 0.2817188376 * g + 0.6299787005 * b) * keep).pow(3)
    return Color(
        gamma(4.0767416621 * l - 3.3077115913 * m + 0.2309699292 * s),
        gamma(-1.2684380046 * l + 2.6097574011 * m - 0.3413193965 * s),
        gamma(-0.0041960863 * l - 0.7034186147 * m + 1.7076147010 * s),
    )
}
