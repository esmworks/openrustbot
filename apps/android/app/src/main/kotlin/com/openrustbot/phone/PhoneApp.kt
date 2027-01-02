package com.openrustbot.phone

import android.app.Application
import android.content.Context
import android.net.ConnectivityManager
import android.net.Network
import android.os.Build
import android.os.SystemClock
import android.provider.Settings
import androidx.compose.runtime.getValue
import androidx.compose.runtime.mutableStateListOf
import androidx.compose.runtime.mutableStateOf
import androidx.compose.runtime.setValue
import androidx.lifecycle.DefaultLifecycleObserver
import androidx.lifecycle.LifecycleOwner
import androidx.lifecycle.ProcessLifecycleOwner
import com.openrustbot.kit.Api
import com.openrustbot.kit.Credentials
import com.openrustbot.kit.PairCode
import com.openrustbot.kit.SavedServer
import com.openrustbot.kit.ServerError
import com.openrustbot.kit.ServerList
import com.openrustbot.kit.chatOfLink
import com.openrustbot.kit.connectCode
import com.openrustbot.kit.listedChats
import com.openrustbot.kit.pairCode
import com.openrustbot.phone.ui.Look
import kotlinx.coroutines.Job
import kotlinx.coroutines.MainScope
import kotlinx.coroutines.delay
import kotlinx.coroutines.launch
import java.util.Locale
import kotlin.time.Duration
import kotlin.time.Duration.Companion.milliseconds
import kotlin.time.Duration.Companion.seconds

/** The language the app shows, for what the server says to be shown as it comes. */
fun language(): String = Locale.getDefault().language

/** What went wrong, in the person's language: the server's own sentence, or that it could not be reached. */
fun Context.told(why: ServerError): String =
    if (why.unreached) getString(R.string.unreachable) else why.message.orEmpty()

class PhoneApp : Application() {
    lateinit var phone: Phone
        private set

    override fun onCreate() {
        super.onCreate()
        phone = Phone(this)
    }
}

/** A screen of the app over the list of bots. */
sealed interface Page {
    data object Bots : Page
    data class Chats(val bot: String) : Page
    data class Chat(val chat: String) : Page
    data object Settings : Page

    /** Pairing with a server; `code` is from a link opened outside the app, which the person is asked about first. */
    data class Connect(val code: PairCode? = null) : Page
    data object ByHand : Page
}

/** What the app is, whichever screen shows: the servers this phone is paired with, the open one, and where the person is. */
class Phone(private val app: Application) {
    private val scope = MainScope()
    private val vault = Vault(app)
    private val kept = KeptChats(app)
    val notices = Notices(app, vault)
    val look = Look(app)

    var servers by mutableStateOf(vault.servers())
        private set
    var session by mutableStateOf<Session?>(null)
        private set

    /** The person was asked, since the app was opened, to let it onto the phone's own network. */
    var askedForNetwork = false

    /** Why there is no server to show any more. */
    var refused by mutableStateOf(false)
        private set

    /** The pages open, the last on top. */
    val pages = mutableStateListOf<Page>(Page.Bots)

    /** The app is on the screen. */
    var inFront = false
        private set
    private var leftAt = 0L
    private var leaving: Job? = null

    init {
        openCurrent()
        ProcessLifecycleOwner.get().lifecycle.addObserver(object : DefaultLifecycleObserver {
            override fun onStart(owner: LifecycleOwner) = cameBack()
            override fun onStop(owner: LifecycleOwner) = left()
        })
        // As long as the process: the app is one.
        app.getSystemService(ConnectivityManager::class.java).registerDefaultNetworkCallback(object : ConnectivityManager.NetworkCallback() {
            private var last: Network? = null

            override fun onAvailable(network: Network) {
                // A socket made on the network before this one is dead and never says so.
                val changed = last != null && last != network
                last = network
                scope.launch { session?.wake(if (changed) Duration.INFINITE else Duration.ZERO) }
            }
        })
    }

    private fun cameBack() {
        inFront = true
        leaving?.cancel()
        leaving = null
        session?.store?.back()
        session?.start()
        if (leftAt > 0) session?.wake((SystemClock.elapsedRealtime() - leftAt).milliseconds)
        notices.register(session)
        session?.store?.state?.value?.let { s -> if (s.showing) s.chat?.let(notices::clear) }
    }

    private fun left() {
        inFront = false
        leftAt = SystemClock.elapsedRealtime()
        session?.away()
        // A moment in another app, to pick a photo or copy a word, does not end the connection.
        leaving = scope.launch {
            delay(20.seconds)
            session?.stop()
        }
    }

    private fun openCurrent() {
        session?.close()
        val server = servers.current
        session = server?.let { s -> Session(s, kept, app::told) { lostAccess(s.id) } }
        if (inFront) session?.start()
    }

    private fun keep(list: ServerList) {
        servers = list
        vault.keep(list)
    }

    fun open(server: String) {
        if (session?.server?.id != server) {
            session?.stop()
            keep(servers.copy(open = server))
            openCurrent()
            notices.register(session)
        }
        home()
    }

    /** Pairs this phone by the code of a QR code. */
    suspend fun pair(code: PairCode) = add(Api.pair(code, deviceName(), language()))

    /** Connects by an address and the owner's key written by hand; `code` is from the authenticator app, when one is set. */
    suspend fun connect(address: String, key: String, code: String?) =
        add(Credentials.withKey(Credentials(address, key), code, deviceName(), language()))

    fun add(credentials: Credentials) {
        session?.stop()
        refused = false
        keep(servers.adding(SavedServer(credentials)))
        openCurrent()
        home()
        notices.register(session)
    }

    /** Leaves the server: this phone's session on it ends, and what was kept of it goes. */
    fun signOut(server: SavedServer) {
        scope.launch {
            val api = Api(server.credentials.endpoint, language())
            // The phone leaves all the same when the server is not reached: its owner can end the session there.
            runCatching { server.pushDevice?.let { api.forgetPush(it) } }
            runCatching { server.credentials.session?.let { api.signOut(it) } }
        }
        forget(server.id)
    }

    private fun lostAccess(server: String) {
        refused = true
        forget(server)
    }

    private fun forget(server: String) {
        if (session?.server?.id == server) session?.close()
        keep(servers.removing(server))
        kept.forget(server)
        if (servers.servers.isEmpty()) vault.forgetSealKey()
        openCurrent()
        home()
    }

    /** The server's entry for this phone's notices, to take back when the phone leaves it. */
    fun keepPushDevice(server: String, device: String) {
        if (servers.servers.any { it.id == server && it.pushDevice != device }) keep(servers.changing(server) { it.copy(pushDevice = device) })
    }

    // Where the person is.

    /** Opens the chat the bot was last written in, or its first one. */
    fun openBot(bot: String) {
        val s = session ?: return
        val state = s.store.state.value
        val last = state.listedChats(bot, System.currentTimeMillis()).firstOrNull() ?: state.chatsOf(bot).firstOrNull()
        if (last != null) show(Page.Chat(last.id)) else newChat(bot)
    }

    fun newChat(bot: String) {
        val s = session ?: return
        s.run(bot) { api ->
            val chat = api.newChat(bot)
            s.store.putChat(chat)
            // The list of the bot's chats is not what back returns to from a chat just made.
            if (pages.lastOrNull() is Page.Chats || pages.lastOrNull() is Page.Chat) back()
            show(Page.Chat(chat.id))
        }
    }

    fun home() {
        pages.clear()
        pages += Page.Bots
    }

    fun show(page: Page) {
        if (pages.lastOrNull() != page) pages += page
    }

    fun back() {
        if (pages.size > 1) pages.removeAt(pages.size - 1)
    }

    /** A link opened outside the app, or a notice tapped. */
    fun follow(link: String) {
        pairCode(link)?.let { code ->
            home()
            return show(Page.Connect(code))
        }
        connectCode(link)?.let { return notices.signedIn(it, session) }
        val chat = chatOfLink(link) ?: return
        if (session == null) return
        home()
        show(Page.Chat(chat))
    }

    /** The name the server lists this phone by. */
    private fun deviceName(): String = Settings.Global.getString(app.contentResolver, Settings.Global.DEVICE_NAME)?.ifBlank { null } ?: "${Build.MANUFACTURER} ${Build.MODEL}"
}
