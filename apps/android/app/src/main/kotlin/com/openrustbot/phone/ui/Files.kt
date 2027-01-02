package com.openrustbot.phone.ui

import android.content.ActivityNotFoundException
import android.content.ContentResolver
import android.content.Context
import android.content.Intent
import android.net.Uri
import android.provider.OpenableColumns
import android.webkit.MimeTypeMap
import androidx.core.content.FileProvider
import com.openrustbot.kit.webLink
import com.openrustbot.phone.Picked
import com.openrustbot.phone.R
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.withContext
import java.io.ByteArrayOutputStream
import java.io.File
import java.io.IOException

/** The largest file the server takes. */
private const val LARGEST = 25 * 1024 * 1024

/** A file that could not be picked, in words for the person. */
class Unpicked(message: String) : Exception(message)

/** Reads a file the person picked; refuses one the server would, without reading all of it. */
suspend fun pick(context: Context, uri: Uri): Picked = withContext(Dispatchers.IO) {
    val resolver: ContentResolver = context.contentResolver
    var name = uri.lastPathSegment?.substringAfterLast('/') ?: "file"
    try {
        resolver.query(uri, arrayOf(OpenableColumns.DISPLAY_NAME), null, null, null)?.use { c -> if (c.moveToFirst()) c.getString(0)?.let { name = it } }
        val out = ByteArrayOutputStream()
        (resolver.openInputStream(uri) ?: throw IOException()).use { from ->
            val some = ByteArray(64 * 1024)
            while (true) {
                val n = from.read(some)
                if (n < 0) break
                out.write(some, 0, n)
                if (out.size() > LARGEST) throw Unpicked(context.getString(R.string.file_too_large, name))
            }
        }
        Picked(name, resolver.getType(uri) ?: mimeOf(name), out.toByteArray())
    } catch (e: IOException) {
        throw Unpicked(context.getString(R.string.file_unread, name, e.localizedMessage.orEmpty()))
    } catch (e: SecurityException) {
        throw Unpicked(context.getString(R.string.file_unread, name, e.localizedMessage.orEmpty()))
    }
}

private fun mimeOf(name: String) = MimeTypeMap.getSingleton().getMimeTypeFromExtension(name.substringAfterLast('.', "").lowercase()) ?: "application/octet-stream"

/**
 * Opens a file in whichever app the person reads its kind with. Only the last one opened is kept on the phone, as the
 * other app reads it after this returns.
 */
suspend fun openFile(context: Context, name: String, mime: String?, data: ByteArray) {
    val file = withContext(Dispatchers.IO) {
        val folder = File(context.cacheDir, "files")
        folder.deleteRecursively()
        folder.mkdirs()
        // A name is words of the sender's: it must not say where the file goes.
        File(folder, name.substringAfterLast('/').replace(Regex("[\\\\:\\u0000]"), "_").trimStart('.').take(120).ifBlank { "file" }).apply { writeBytes(data) }
    }
    val uri = FileProvider.getUriForFile(context, "${context.packageName}.files", file)
    val kind = mime?.takeIf { '/' in it && it != "application/octet-stream" } ?: mimeOf(file.name)
    val view = Intent(Intent.ACTION_VIEW).setDataAndType(uri, kind).addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
    try {
        context.startActivity(view)
    } catch (_: ActivityNotFoundException) {
        // No app shows its kind: it can still be sent on or saved.
        val send = Intent(Intent.ACTION_SEND).setType(kind).putExtra(Intent.EXTRA_STREAM, uri).addFlags(Intent.FLAG_GRANT_READ_URI_PERMISSION)
        context.startActivity(Intent.createChooser(send, file.name))
    }
}

/** Opens a web or mail address in the person's own app for it; false when it is neither. */
fun openWeb(context: Context, link: String): Boolean {
    val to = webLink(link) ?: return false
    runCatching { context.startActivity(Intent(Intent.ACTION_VIEW, Uri.parse(to))) }
    return true
}
