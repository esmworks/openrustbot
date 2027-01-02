package com.openrustbot.kit

import kotlinx.coroutines.CoroutineDispatcher
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.coroutineScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.isActive
import kotlinx.coroutines.withContext
import kotlinx.coroutines.withTimeoutOrNull
import kotlinx.serialization.encodeToString
import okhttp3.Request
import okhttp3.Response
import okhttp3.WebSocket
import okhttp3.WebSocketListener
import java.io.IOException
import java.util.concurrent.TimeUnit
import kotlin.random.Random
import kotlin.time.Duration
import kotlin.time.Duration.Companion.milliseconds
import kotlin.time.Duration.Companion.seconds

/** How long the feed waits on the server before it gives a connection up. */
class FeedLimits(
    /**
     * How often the server is asked for a pong, and how long it has to answer. A connection can die without closing
     * when the network changes under it; nothing else ever tells the app, which would show no new message.
     */
    val ping: Duration = 25.seconds,
    /** How long opening may take until the server's first word. Opening can hang the same way. */
    val opening: Duration = 30.seconds,
    /** The wait before the next try, which doubles up to `longest` while the server does not answer. */
    val shortest: Duration = 500.milliseconds,
    val longest: Duration = 10.seconds,
    /**
     * Away from the screen for this long, and the connection is made anew without asking whether it lives: the system
     * stops an app's network soon after it leaves the screen, and waiting for a pong that will not come kept the person
     * looking at old messages.
     */
    val away: Duration = 10.seconds,
    /** How long asking whether the key still works may take: over a dead network it must not hold the next try up. */
    val question: Duration = 4.seconds,
)

/** The socket the feed reads, so that a test can stand in for the network. */
interface FeedSocket {
    /** What the server says, in order; the channel closes with why the socket did. */
    val words: Channel<String>
    fun send(text: String)
    fun close()
}

/** The server refused the key as the socket opened. */
class KeyRefused : IOException("The server refused the key.")

/**
 * Keeps one WebSocket open, subscribing from the store's last rev, and reconnects when it drops or falls silent. It
 * runs while `run` does; ending that closes the socket.
 */
class Feed(
    private val store: ChatStore,
    private val limits: FeedLimits = FeedLimits(),
    /** Where the words are decoded: a long chat's would hold the screen up. */
    private val decoding: CoroutineDispatcher = Dispatchers.Default,
    /** Whether the server refuses the key, asked over HTTP after a socket failed. */
    private val refused: suspend () -> Boolean,
    private val open: () -> FeedSocket,
) {
    /** The app's own: one WebSocket to the server at `api`. */
    constructor(api: Api, store: ChatStore, limits: FeedLimits = FeedLimits()) : this(
        store, limits,
        refused = {
            try {
                api.order("GET", "/api/sessions")
                false
            } catch (e: ServerError) {
                e.unauthorized
            }
        },
        open = { HttpSocket(api.endpoint, limits) },
    )

    /** Ends the wait before the next try, or the socket open now. */
    private val wakes = Channel<Unit>(Channel.CONFLATED)
    private var socket: FeedSocket? = null

    /** The socket was closed here to be made anew, which says nothing of the key. */
    private var renewing = false

    /**
     * Back on the screen after `away`, or on a network again: a feed waiting to try again tries now, and a socket left
     * for long is made anew.
     */
    fun wake(away: Duration = Duration.ZERO) {
        wakes.trySend(Unit)
        if (away < limits.away) return
        val ws = socket ?: return
        renewing = true
        ws.close()
    }

    /** Runs until its coroutine is ended; returns only when the server no longer takes the key. */
    suspend fun run() {
        var wait = limits.shortest
        while (true) {
            val why = try {
                connect { wait = limits.shortest }
                null
            } catch (e: IOException) {
                e
            }
            if (store.startOver) {
                // What was kept is gone; that socket subscribed from its rev, so a new one asks for all.
                store.startOver = false
                continue
            }
            if (renewing) {
                renewing = false
                continue
            }
            store.setConnection(false, why?.message ?: "The server closed the connection.")
            // A refused upgrade looks like any dropped socket; ask over HTTP whether the key still works.
            if (why is KeyRefused || withTimeoutOrNull(limits.question) { refused() } == true) return
            // Spread, so the phones that lost a server together do not all come back in the same instant.
            val woken = withTimeoutOrNull(wait * Random.nextDouble(0.8, 1.2)) { wakes.receive() } != null
            wait = if (woken) limits.shortest else minOf(wait * 2, limits.longest)
        }
    }

    private suspend fun connect(heard: () -> Unit) = coroutineScope {
        val ws = open()
        socket = ws
        // A wake from before this socket is answered by it.
        wakes.tryReceive()
        try {
            ws.send(wire.encodeToString<ClientMsg>(ClientMsgSubscribe(since = store.state.value.lastRev)))
            var first = true
            while (isActive) {
                val word = if (first) {
                    withTimeoutOrNull(limits.opening) { ws.words.receiveCatching() } ?: throw IOException("The server did not answer.")
                } else {
                    ws.words.receiveCatching()
                }
                if (word.isClosed) throw (word.exceptionOrNull() as? IOException ?: IOException("The connection closed."))
                // All that waits is taken at once: after a while away hundreds of changes come one behind another, and a
                // chat drawn again for each of them left the app looking stuck until the last had come.
                val waiting = mutableListOf(word.getOrThrow())
                while (waiting.size < BATCH) waiting += ws.words.tryReceive().getOrNull() ?: break
                val read = withContext(decoding) { waiting.map { runCatching { wire.decodeFromString<ServerMsg>(it) } } }
                if (first) store.setConnection(true, null)
                first = false
                heard()
                store.apply(read)
                if (store.startOver) return@coroutineScope
            }
        } finally {
            socket = null
            ws.close()
        }
    }

    private companion object {
        /** So a long past comes in parts that show, and not all at its end. */
        const val BATCH = 500
    }
}

private class HttpSocket(endpoint: Endpoint, limits: FeedLimits) : FeedSocket {
    override val words = Channel<String>(Channel.UNLIMITED)

    private val listener = object : WebSocketListener() {
        override fun onMessage(webSocket: WebSocket, text: String) {
            words.trySend(text)
        }

        override fun onClosing(webSocket: WebSocket, code: Int, reason: String) {
            webSocket.close(1000, null)
            words.close(IOException(reason.ifEmpty { "The server closed the connection." }))
        }

        override fun onFailure(webSocket: WebSocket, t: Throwable, response: Response?) {
            words.close(if (response?.code == 401) KeyRefused() else t as? IOException ?: IOException(t))
        }
    }

    private val socket = http.newBuilder()
        // The client closes a socket whose ping was not answered by the next one.
        .pingInterval(limits.ping.inWholeMilliseconds, TimeUnit.MILLISECONDS)
        .readTimeout(0, TimeUnit.MILLISECONDS)
        .build()
        .newWebSocket(
            Request.Builder().url(endpoint.base.trimEnd('/') + "/api/ws").header("Authorization", "Bearer ${endpoint.key}").build(),
            listener,
        )

    override fun send(text: String) {
        socket.send(text)
    }

    override fun close() {
        socket.cancel()
        words.close()
    }
}
