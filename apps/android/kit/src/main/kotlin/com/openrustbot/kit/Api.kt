package com.openrustbot.kit

import kotlinx.coroutines.suspendCancellableCoroutine
import kotlinx.serialization.encodeToString
import kotlinx.serialization.json.intOrNull
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import okhttp3.Call
import okhttp3.Callback
import okhttp3.HttpUrl
import okhttp3.HttpUrl.Companion.toHttpUrlOrNull
import okhttp3.MediaType.Companion.toMediaTypeOrNull
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import okhttp3.Response
import java.io.IOException
import java.util.Base64
import java.util.concurrent.TimeUnit
import kotlin.coroutines.resume
import kotlin.coroutines.resumeWithException

/** Where the server is and the key to reach it. The key goes in `Authorization: Bearer`, never in a URL. */
data class Endpoint(val base: String, val key: String) {
    // A key must not reach a log through a printed endpoint.
    override fun toString() = "Endpoint($base)"
}

/** The server's refusal in its own words, or why it was not reached (`status` 0). */
class ServerError(message: String, val status: Int = 0, val code: ErrorCode? = null, cause: Throwable? = null) :
    Exception(message, cause) {
    /** The server no longer knows this phone's key: its session was ended or the person removed. */
    val unauthorized get() = status == 401

    /** No answer came at all; the message is then the phone's own technical one. */
    val unreached get() = status == 0 && cause is IOException
}

/** The one HTTP client, whose connections and threads every server shares. */
internal val http: OkHttpClient = OkHttpClient.Builder()
    .connectTimeout(15, TimeUnit.SECONDS)
    .readTimeout(60, TimeUnit.SECONDS)
    .writeTimeout(60, TimeUnit.SECONDS)
    .build()

/** HTTP commands. `language` is the language the app shows, as the server's refusals are shown as they come. */
class Api(val endpoint: Endpoint, val language: String = "en") {
    suspend fun state(): ServerState = get("/api/state")

    suspend fun people(): List<PersonInfo> = get("/api/people")

    /**
     * Sends a person's message. `files` are ids from [upload], and with files the text may be empty; `replyTo` is the
     * message it answers.
     */
    suspend fun send(chat: String, nonce: String, text: String, files: List<String> = emptyList(), replyTo: String? = null): Sent =
        send("POST", "/api/chats/$chat/messages", SendMessage(clientNonce = nonce, text = text, files = files.ifEmpty { null }, replyTo = replyTo))

    suspend fun stop(chat: String) = order("POST", "/api/chats/$chat/stop")

    suspend fun continueTurn(chat: String) = order("POST", "/api/chats/$chat/continue")

    suspend fun newChat(bot: String): Chat = send("POST", "/api/bots/$bot/chats", EditChat())

    suspend fun readChat(chat: String, at: Long) = order("PUT", "/api/chats/$chat/read", wire.encodeToString(ReadChat(at = at)))

    /** Answers a card: for each question or field, the chosen option ids or the one text written. */
    suspend fun answerCard(card: String, values: List<CardValue>): Card = send("POST", "/api/cards/$card/answer", AnswerCard(values = values))

    /** Closes a card without answering it. */
    suspend fun skipCard(card: String): Card = wire.decodeFromString(raw("POST", "/api/cards/$card/skip").decodeToString())

    /** Sends a file for a later message. */
    suspend fun upload(name: String, mime: String, data: ByteArray): FileInfo =
        wire.decodeFromString(raw("POST", "/api/files", data, mime, listOf("name" to name)).decodeToString())

    /** The bytes of a file sent in a chat the person is in. */
    suspend fun download(file: String): ByteArray = raw("GET", "/api/files/$file")

    /** The bytes of a file the bot names in a chat, such as a picture on a card. */
    suspend fun chatFile(chat: String, path: String): ByteArray = raw("GET", "/api/chats/$chat/file", query = listOf("path" to path))

    /** A bot's picture, kept by the server under the hash of its bytes. */
    suspend fun botPicture(hash: String): ByteArray? = get<BotPicture>("/api/bot-pictures/$hash").picture?.let(::dataUrlBytes)

    /** Ends this phone's own session on the server. */
    suspend fun signOut(session: String) = order("DELETE", "/api/sessions/$session")

    suspend fun registerPush(phone: PushRegister): PushDevice = send("PUT", "/api/push/device", phone)

    /** Sends a notice to the person's phones to see that they come; how many took it. */
    suspend fun testPush(): Int = wire.parseToJsonElement(raw("POST", "/api/push/test").decodeToString()).jsonObject["sent"]?.jsonPrimitive?.intOrNull ?: 0

    suspend fun forgetPush(device: String) = order("DELETE", "/api/push/devices/$device")

    internal suspend inline fun <reified T> get(path: String, query: List<Pair<String, String>> = emptyList()): T =
        wire.decodeFromString(raw("GET", path, query = query).decodeToString())

    internal suspend inline fun <reified B, reified T> send(method: String, path: String, body: B): T =
        wire.decodeFromString(raw(method, path, wire.encodeToString(body).encodeToByteArray()).decodeToString())

    /** A command whose answer says nothing more than that it was done. */
    internal suspend fun order(method: String, path: String, body: String? = null) {
        raw(method, path, body?.encodeToByteArray())
    }

    internal suspend fun raw(
        method: String,
        path: String,
        body: ByteArray? = null,
        type: String = "application/json",
        query: List<Pair<String, String>> = emptyList(),
    ): ByteArray {
        val url = url(path, query) ?: throw ServerError("The address could not be read.")
        // The client refuses a command of these methods without a body, which most of the server's take none of.
        val sent = body ?: if (method == "GET" || method == "DELETE") null else ByteArray(0)
        val request = Request.Builder().url(url).header("Accept-Language", language)
            .apply { if (endpoint.key.isNotEmpty()) header("Authorization", "Bearer ${endpoint.key}") }
            .method(method, sent?.toRequestBody(if (body == null) null else type.toMediaTypeOrNull()))
            .build()
        val (status, answer) = try {
            http.newCall(request).answer()
        } catch (e: IOException) {
            throw ServerError(e.message ?: "The server could not be reached.", cause = e)
        }
        if (status in 200..299) return answer
        val said = runCatching { wire.decodeFromString<ApiError>(answer.decodeToString()) }.getOrNull()
        throw ServerError(said?.message ?: "The server answered $status.", status, said?.code)
    }

    private fun url(path: String, query: List<Pair<String, String>>): HttpUrl? {
        val builder = (endpoint.base.trimEnd('/') + path).toHttpUrlOrNull()?.newBuilder() ?: return null
        for ((name, value) in query) builder.addQueryParameter(name, value)
        return builder.build()
    }

    companion object {
        /** Trades the code from a QR code for a session of this phone's own; needs no key. */
        suspend fun pair(code: PairCode, device: String, language: String): Credentials {
            val api = Api(Endpoint(code.url, ""), language)
            val made: DeviceToken = api.send("POST", "/api/sessions/pair", PairDevice(code = code.code, device = device))
            return Credentials(code.url, made.token, made.session)
        }
    }
}

/** The bytes a base64 `data:` URL carries. */
fun dataUrlBytes(url: String): ByteArray? =
    if (!url.startsWith("data:") || ',' !in url) null else runCatching { Base64.getMimeDecoder().decode(url.substringAfter(',')) }.getOrNull()

/** The status and the whole body; a call left by its coroutine is ended. */
private suspend fun Call.answer(): Pair<Int, ByteArray> = suspendCancellableCoroutine { c ->
    c.invokeOnCancellation { cancel() }
    enqueue(object : Callback {
        override fun onFailure(call: Call, e: IOException) {
            if (!c.isCancelled) c.resumeWithException(e)
        }

        override fun onResponse(call: Call, response: Response) {
            val read = runCatching { response.use { it.code to it.body.bytes() } }
            if (!c.isCancelled) read.fold({ c.resume(it) }, { c.resumeWithException(it) })
        }
    })
}
