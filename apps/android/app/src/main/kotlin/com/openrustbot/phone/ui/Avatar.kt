package com.openrustbot.phone.ui

import android.content.Context
import android.graphics.Bitmap
import android.graphics.BitmapFactory
import android.util.LruCache
import androidx.compose.foundation.Canvas
import androidx.compose.foundation.Image
import androidx.compose.foundation.background
import androidx.compose.foundation.layout.Box
import androidx.compose.foundation.layout.BoxScope
import androidx.compose.foundation.layout.offset
import androidx.compose.foundation.layout.size
import androidx.compose.foundation.shape.CircleShape
import androidx.compose.runtime.Composable
import androidx.compose.runtime.LaunchedEffect
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.remember
import androidx.compose.runtime.setValue
import androidx.compose.runtime.staticCompositionLocalOf
import androidx.compose.ui.Alignment
import androidx.compose.ui.Modifier
import androidx.compose.ui.draw.clip
import androidx.compose.ui.geometry.CornerRadius
import androidx.compose.ui.geometry.Offset
import androidx.compose.ui.geometry.Size
import androidx.compose.ui.graphics.Color
import androidx.compose.ui.graphics.ImageBitmap
import androidx.compose.ui.graphics.Path
import androidx.compose.ui.graphics.asImageBitmap
import androidx.compose.ui.graphics.drawscope.scale
import androidx.compose.ui.graphics.vector.PathParser
import androidx.compose.ui.layout.ContentScale
import androidx.compose.ui.platform.LocalContext
import androidx.compose.ui.semantics.clearAndSetSemantics
import androidx.compose.ui.semantics.contentDescription
import androidx.compose.ui.text.font.FontWeight
import androidx.compose.ui.unit.Dp
import androidx.compose.ui.unit.dp
import androidx.compose.ui.unit.sp
import com.openrustbot.kit.Api
import com.openrustbot.kit.Bot
import com.openrustbot.kit.GroupBot
import com.openrustbot.kit.dataUrlBytes
import kotlinx.coroutines.CancellationException
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext

/** The open server, asked for the pictures it keeps. */
val LocalApi = staticCompositionLocalOf<Api?> { null }

/** Pictures decoded lately, by where they came from; at most this many bytes of them. */
private val pictures = object : LruCache<String, ImageBitmap>(48 * 1024 * 1024) {
    override fun sizeOf(key: String, value: ImageBitmap) = value.width * value.height * 4
}

/** A picture's bytes decoded, no wider or taller than about `side` needs. */
private fun decoded(data: ByteArray, side: Int): ImageBitmap? {
    val bounds = BitmapFactory.Options().apply { inJustDecodeBounds = true }
    BitmapFactory.decodeByteArray(data, 0, data.size, bounds)
    if (bounds.outWidth <= 0 || bounds.outHeight <= 0) return null
    var step = 1
    while (maxOf(bounds.outWidth, bounds.outHeight) / (step * 2) >= side) step *= 2
    val options = BitmapFactory.Options().apply {
        inSampleSize = step
        inPreferredConfig = Bitmap.Config.ARGB_8888
    }
    return BitmapFactory.decodeByteArray(data, 0, data.size, options)?.asImageBitmap()
}

/** A picture, none until it has come or when it cannot be had. `key` says where it is from; none asks for nothing. */
@Composable
fun picture(key: String?, side: Int, load: suspend (Context) -> ByteArray?): ImageBitmap? {
    val context = LocalContext.current.applicationContext
    var shown by remember(key) { mutableStateOf(key?.let(pictures::get)) }
    LaunchedEffect(key) {
        if (key == null || shown != null) return@LaunchedEffect
        shown = withContext(Dispatchers.IO) {
            try {
                load(context)?.let { decoded(it, side) }?.also { pictures.put(key, it) }
            } catch (e: CancellationException) {
                throw e
            } catch (e: Exception) {
                null
            }
        }
    }
    return shown
}

private val outlines = HashMap<String, Path>()

@Composable
fun BotAvatar(bot: Bot, size: Dp) = BotAvatar(bot.id, bot.name, bot.avatar, bot.color, size)

/**
 * A bot's face: a figure of its own, else a drawn face in its colour, a picture, a short emoji on a tint of its colour,
 * else its initial on its colour, which stands in for a picture until it has come.
 */
@Composable
fun BotAvatar(id: String, name: String, avatar: String?, color: String?, size: Dp) {
    val own = avatar?.trim().orEmpty()
    val tint = botColor(id, color, avatar)
    val figure = figure(avatar)?.first
    val kept = own.takeIf { it.startsWith("picture:") }?.removePrefix("picture:")?.takeIf { Regex("[0-9a-fA-F]{16}").matches(it) }
    val api = LocalApi.current
    val image = picture(own.takeIf { figure != null || kept != null || own.startsWith("data:image/") }?.let { "${api?.endpoint?.base.takeIf { kept != null }} $own" }, 256) { context ->
        when {
            figure != null -> context.assets.open("$figure.png").use { it.readBytes() }
            kept != null -> api?.botPicture(kept)
            else -> dataUrlBytes(own)
        }
    }
    // The name beside it says whose it is.
    Box(Modifier.size(size).clearAndSetSemantics {}, Alignment.Center) {
        val drawn = if (figure == null && (own.startsWith("object:") || own.startsWith("shape:"))) faces[own.substringAfter(':')] ?: faces.values.first() else null
        when {
            image != null && figure != null -> Image(image, null, Modifier.size(size))
            image != null -> Image(image, null, Modifier.size(size).clip(CircleShape), contentScale = ContentScale.Crop)
            figure != null -> Unit
            drawn != null -> DrawnFace(drawn, tint, size)
            own.isNotEmpty() && own.length <= 8 && ':' !in own -> Box(Modifier.size(size).background(tint.copy(alpha = 0.22f), CircleShape), Alignment.Center) {
                Say(own, (size.value * 0.5f).sp, lines = 1)
            }
            else -> Box(Modifier.size(size).background(tint, CircleShape), Alignment.Center) {
                Say(name.trim().firstOrNull()?.uppercase() ?: "?", (size.value * 0.42f).sp, Color.White, FontWeight.SemiBold, 1)
            }
        }
    }
}

@Composable
private fun DrawnFace(face: Face, color: Color, size: Dp) {
    val path = outlines.getOrPut(face.outline) { PathParser().parsePathString(face.outline).toPath() }
    Canvas(Modifier.size(size)) {
        scale(this.size.minDimension / 100f, Offset.Zero) {
            drawPath(path, color)
            val eye = Size(7.5f * face.scale, 19f * face.scale)
            for (side in listOf(-0.7f, 0.7f)) {
                drawRoundRect(Color.White, Offset(face.eyeX + side * face.apart - eye.width / 2, face.eyeY - eye.height / 2), eye, CornerRadius(eye.width / 2))
            }
        }
    }
}

/** The bots of a group chat, up to four, in the place of one face. */
@Composable
fun GroupFace(bots: List<GroupBot>, size: Dp) {
    if (bots.size == 1) return bots.first().let { BotAvatar(it.id, it.name, it.avatar, it.color, size) }
    Box(Modifier.size(size)) {
        val places = if (bots.size == 2) listOf(Alignment.TopStart, Alignment.BottomEnd) else listOf(Alignment.TopStart, Alignment.TopEnd, Alignment.BottomStart, Alignment.BottomEnd)
        bots.zip(places).forEach { (bot, place) ->
            Box(Modifier.align(place)) { BotAvatar(bot.id, bot.name, bot.avatar, bot.color, size * if (bots.size == 2) 0.62f else 0.48f) }
        }
    }
}

/** A dot at an edge of a face: a running turn, or new words. */
@Composable
fun BoxScope.FaceDot(color: Color, place: Alignment, label: String? = null) {
    Box(
        Modifier.align(place).offset(1.dp, 1.dp).size(15.dp).background(palette.sidebar, CircleShape).then(if (label != null) Modifier.clearAndSetSemantics { contentDescription = label } else Modifier),
        Alignment.Center,
    ) { Box(Modifier.size(11.dp).background(color, CircleShape)) }
}
