package com.openrustbot.phone

import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateMapOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import com.openrustbot.kit.Api
import com.openrustbot.kit.AuthorPerson
import com.openrustbot.kit.ChatMessage
import com.openrustbot.kit.ChatStore
import com.openrustbot.kit.Feed
import com.openrustbot.kit.MessageStatus
import com.openrustbot.kit.Part
import com.openrustbot.kit.PartFile
import com.openrustbot.kit.PartText
import com.openrustbot.kit.Person
import com.openrustbot.kit.PersonInfo
import com.openrustbot.kit.ReadPoint
import com.openrustbot.kit.SavedServer
import com.openrustbot.kit.ServerError
import com.openrustbot.kit.Unsent
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.Job
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.cancel
import kotlinx.coroutines.delay
import kotlinx.coroutines.flow.collectLatest
import kotlinx.coroutines.flow.distinctUntilChanged
import kotlinx.coroutines.flow.map
import kotlinx.coroutines.launch
import kotlinx.coroutines.withContext
import java.util.UUID
import kotlin.time.Duration
import kotlin.time.Duration.Companion.seconds

/** A file picked for a message and not sent yet. */
class Picked(val name: String, val mime: String, val data: ByteArray) {
    val id: String = UUID.randomUUID().toString()
}

/**
 * The server the app shows: its chats, the feed that keeps them current while the app is on screen, and what the person
 * sends. It lives as long as the server is the open one, longer than any screen, so a message on its way is not lost
 * when its chat is left.
 */
class Session(
    val server: SavedServer,
    private val kept: KeptChats,
    /** What went wrong, in the person's language. */
    private val told: (ServerError) -> String,
    private val refused: () -> Unit,
) {
    private val scope = CoroutineScope(SupervisorJob() + Dispatchers.Main.immediate)
    val api = Api(server.credentials.endpoint, language())
    val store = ChatStore()
    private val feed = Feed(api, store)
    private var running: Job? = null

    var me by mutableStateOf<Person?>(null)
        private set

    /** What was kept on this phone was read, so the chats can be shown. */
    var opened by mutableStateOf(false)
        private set
    private var people: List<PersonInfo> = emptyList()

    /** The files picked for each chat's next message, and the message it answers. */
    val picked = mutableStateMapOf<String, List<Picked>>()
    val replying = mutableStateMapOf<String, ChatMessage>()

    /** What went wrong last in each chat, until something is sent there. */
    val problems = mutableStateMapOf<String, String>()

    private val reading = scope.launch {
        val snapshot = withContext(Dispatchers.IO) { kept.read(server.id) }
        if (snapshot != null) {
            store.restore(snapshot)
            me = snapshot.me
            people = snapshot.people
        }
        opened = true
    }

    /** Keeps the chats current until `stop`. */
    fun start() {
        if (running?.isActive == true) return
        running = scope.launch {
            reading.join()
            launch { catalog() }
            launch { reads() }
            feed.run()
            // It ends only when the server does not know this phone's key any more.
            refused()
        }
    }

    fun stop() {
        running?.cancel()
        running = null
        store.setConnection(false, null)
        keep()
    }

    fun wake(away: Duration) = feed.wake(away)

    /** Leaves the server: nothing of it goes on. What was kept stays until `KeptChats.forget`. */
    fun close() = scope.cancel()

    /** Writes the chats to the phone, for when the app is opened next. */
    private fun keep() {
        store.snapshot(me, people)?.let { kept.write(server.id, it) }
    }

    /** The app left the screen. What is there is written at once, as the system may end the app any time from now on. */
    fun away() {
        store.away()
        keep()
    }

    /** Reads the bots and the rest each time the feed connects, and when what it brought of them was from the past. */
    private suspend fun catalog() {
        store.state.map { Triple(it.connected, it.peopleChanges, it.catalogStale && it.caughtUp) }.distinctUntilChanged().collectLatest { (connected) ->
            if (connected) untilDone {
                val state = api.state()
                store.setMe(state.me.id)
                store.setCatalog(state)
                me = state.me
                people = state.people.orEmpty()
            }
        }
    }

    /** Tells the server how far the chat on screen is read, so that the person's other devices know it. */
    private suspend fun reads() {
        var told: ReadPoint? = null
        store.state.map { it.onScreen }.distinctUntilChanged().collectLatest { point ->
            if (point == null || point == told || point.at <= (store.state.value.reads[point.chat] ?: 0)) return@collectLatest
            untilDone { api.readChat(point.chat, point.at) }
            told = point
        }
    }

    /** Tries again only what may work the next time; what the server refused it refuses again. */
    private suspend fun untilDone(work: suspend () -> Unit) {
        while (true) {
            try {
                return work()
            } catch (e: ServerError) {
                if (e.status in 400..499) return
                delay(3.seconds)
            }
        }
    }

    fun failed(chat: String, why: ServerError) {
        problems[chat] = told(why)
    }

    /** Runs an order of the person's in the chat, and says there what went wrong. */
    fun run(chat: String, work: suspend (Api) -> Unit): Job = scope.launch {
        try {
            work(api)
            problems.remove(chat)
        } catch (e: ServerError) {
            failed(chat, e)
        }
    }

    /** Sends what is in the chat's field: its words, its files and the message they answer. */
    fun send(chat: String, words: String, couldNot: (String) -> String) {
        val files = picked.remove(chat).orEmpty()
        send(chat, words.trim(), files, replying.remove(chat), couldNot)
    }

    /** Sends words of their own, such as a short answer the bot offered; what is in the field stays there. */
    fun sendAlone(chat: String, words: String, couldNot: (String) -> String) = send(chat, words, emptyList(), null, couldNot)

    private fun send(chat: String, words: String, files: List<Picked>, answering: ChatMessage?, couldNot: (String) -> String) {
        if (words.isEmpty() && files.isEmpty()) return
        val ids = files.map { it.id }
        val nonce = store.nonceOfUnsent(chat, words, ids, answering?.id) ?: UUID.randomUUID().toString()
        val parts: List<Part> = (if (words.isEmpty()) emptyList() else listOf(PartText(words))) + files.map { PartFile("", it.name, it.mime, it.data.size.toLong()) }
        val person = AuthorPerson(me?.id.orEmpty(), me?.name.orEmpty())
        store.addPending(ChatMessage("$PENDING$nonce", chat, person, parts, System.currentTimeMillis(), clientNonce = nonce, status = MessageStatus.Done))
        problems.remove(chat)
        scope.launch {
            try {
                // Each file goes up first; the message then names them.
                val sent = files.map { api.upload(it.name, it.mime, it.data).id }
                api.send(chat, nonce, words, sent, answering?.id)
            } catch (e: ServerError) {
                if (!store.couldNotSend(Unsent(chat, nonce, words, ids, answering?.id))) return@launch
                // All of it comes back to be sent again, after anything written since.
                if (words.isNotEmpty()) store.addToDraft(chat, words)
                if (files.isNotEmpty()) picked[chat] = files + picked[chat].orEmpty()
                if (answering != null && chat !in replying) replying[chat] = answering
                problems[chat] = couldNot(told(e))
            }
        }
    }

    init {
        // One that failed here turned out to have arrived: its words left the draft, and its files go with them.
        scope.launch {
            store.state.map { it.arrivedLate }.distinctUntilChanged().collect { late ->
                if (late == null) return@collect
                picked[late.chat] = picked[late.chat].orEmpty().filter { it.id !in late.files }
                if (replying[late.chat]?.id == late.replyTo) replying.remove(late.chat)
                problems.remove(late.chat)
            }
        }
    }

    companion object {
        /** What the id of a message not confirmed yet starts with. */
        const val PENDING = "pending-"
    }
}
