package com.openrustbot.kit

import kotlinx.serialization.Serializable
import okhttp3.HttpUrl.Companion.toHttpUrlOrNull
import java.net.URI
import java.net.URLDecoder
import java.util.UUID

/** The scheme of the app's links: a pairing QR code, a chat's address, a notice opening its chat. */
const val LINK_SCHEME = "openrustbot"

private fun fields(link: String, host: String): Map<String, String>? {
    val uri = runCatching { URI(link.trim()) }.getOrNull()?.takeIf { it.scheme == LINK_SCHEME && it.host == host } ?: return null
    return uri.rawQuery.orEmpty().split('&').filter { '=' in it }.associate {
        it.substringBefore('=') to runCatching { URLDecoder.decode(it.substringAfter('='), "UTF-8") }.getOrDefault("")
    }
}

/** The link in the QR code: `openrustbot://pair?url=…&code=…&server=…`; none when `link` is not one. */
fun pairCode(link: String): PairCode? {
    val fields = fields(link, "pair") ?: return null
    val code = fields["code"]?.ifEmpty { null } ?: return null
    val url = fields["url"]?.takeIf { it.toHttpUrlOrNull() != null } ?: return null
    return PairCode(url = url, server = fields["server"], code = code)
}

/** The chat a link opens: `openrustbot://chat/<id>`, one path part of plain characters, the way the server names chats. */
fun chatOfLink(link: String): String? {
    val uri = runCatching { URI(link) }.getOrNull()?.takeIf { it.scheme == LINK_SCHEME && it.host == "chat" } ?: return null
    return uri.path.orEmpty().trim('/').takeIf { Regex("[A-Za-z0-9_-]{1,64}").matches(it) }
}

/** What this phone keeps to reach its server: the address and the phone's own session key. */
@Serializable
data class Credentials(
    val url: String,
    val token: String,
    /** The phone's session on the server, to sign out; none for the owner's access key typed by hand. */
    val session: String? = null,
) {
    val endpoint get() = Endpoint(url, token)

    override fun toString() = "Credentials($url)"

    companion object {
        /**
         * Trades the owner's access key for a session of this phone's own, so a change of the key does not shut the
         * phone out. A server from before that keeps the key itself.
         */
        suspend fun withKey(written: Credentials, code: String?, device: String, language: String): Credentials {
            try {
                val api = Api(Endpoint(written.url, ""), language)
                val made: DeviceToken = api.send("POST", "/api/sessions/key", KeyDevice(key = written.token, code = code, device = device))
                return Credentials(written.url, made.token, made.session)
            } catch (e: ServerError) {
                if (e.status == 404 || e.status == 405) return written
                // An older server takes the path for that of one session and asks who calls before it looks at more, so
                // its answer is that of a wrong key. Whether the key opens it tells the two apart.
                if (e.status != 401 || e.code != ErrorCode.Unauthorized) throw e
                runCatching { Api(written.endpoint, language).state() }.getOrNull() ?: throw e
                return written
            }
        }
    }
}

/** A server this phone can open, reached at its address with the phone's own key. */
@Serializable
data class SavedServer(
    /** Made by this app, so the server's kept chats can be named before it is ever reached. */
    val id: String = UUID.randomUUID().toString(),
    val name: String,
    val credentials: Credentials,
    /** This phone's entry in the server's notices, to take back when the phone leaves it. */
    val pushDevice: String? = null,
) {
    constructor(credentials: Credentials) : this(name = credentials.url.toHttpUrlOrNull()?.host ?: credentials.url, credentials = credentials)

    /** Its host, with the port when the address names one, so two servers on one machine stay apart. */
    val place: String
        get() {
            val url = credentials.url.toHttpUrlOrNull() ?: return credentials.url
            return if (url.port == okhttp3.HttpUrl.defaultPort(url.scheme)) url.host else "${url.host}:${url.port}"
        }
}

/** The servers this phone keeps, and the one open. */
@Serializable
data class ServerList(val servers: List<SavedServer> = emptyList(), val open: String? = null) {
    val current get() = servers.firstOrNull { it.id == open } ?: servers.firstOrNull()

    /**
     * Adds `server`, or for one already kept at that address takes the new key in its place, keeping its id so its chats
     * stay its own; either way it becomes the open one.
     */
    fun adding(server: SavedServer): ServerList {
        val at = servers.indexOfFirst { normal(it.credentials.url) == normal(server.credentials.url) }
        if (at < 0) return ServerList(servers + server, server.id)
        val kept = server.copy(id = servers[at].id, pushDevice = servers[at].pushDevice)
        return ServerList(servers.toMutableList().also { it[at] = kept }, kept.id)
    }

    fun removing(id: String): ServerList {
        val left = servers.filter { it.id != id }
        return ServerList(left, if (open == id) left.firstOrNull()?.id else open)
    }

    fun changing(id: String, change: (SavedServer) -> SavedServer) = copy(servers = servers.map { if (it.id == id) change(it) else it })

    private fun normal(url: String) = url.trim().lowercase().trimEnd('/')

    fun write(): String = wire.encodeToString(serializer(), this)

    companion object {
        /** None when it cannot be read. */
        fun read(json: String): ServerList? = runCatching { wire.decodeFromString(serializer(), json) }.getOrNull()
    }
}

/** The address as written, with `https://` before it when it was pasted without one; none when it names no host. */
fun serverAddress(written: String): String? {
    val text = written.trim()
    return (if ("://" in text) text else "https://$text").takeIf { it.toHttpUrlOrNull() != null }
}
