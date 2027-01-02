package com.openrustbot.kit

import kotlinx.serialization.Serializable
import java.net.URI
import java.net.URLDecoder
import java.security.MessageDigest
import java.security.SecureRandom

/** Where the person's openrustbot.com account is, and the page that signs them in. */
const val ACCOUNT_SERVICE = "https://api.openrustbot.com"
private const val WEBSITE = "https://www.openrustbot.com"

@Serializable
data class AccountUser(val id: String, val email: String, val name: String? = null)

/** This phone signed in to the account: who, and the token its calls carry. */
@Serializable
data class AccountSignIn(val user: AccountUser, val sessionId: String, val token: String) {
    // A token must not reach a log through a printed sign-in.
    override fun toString() = "AccountSignIn(${user.id})"

    fun write(): String = wire.encodeToString(serializer(), this)

    companion object {
        fun read(json: String): AccountSignIn? = runCatching { wire.decodeFromString(serializer(), json) }.getOrNull()
    }
}

/**
 * Calls to the openrustbot.com account. A server linked to it sends notices through it, and it reaches a phone only by a
 * token the phone gave it under its own sign-in.
 */
class AccountClient(signIn: AccountSignIn?, base: String = ACCOUNT_SERVICE) {
    private val api = Api(Endpoint(base, signIn?.token.orEmpty()))

    /** Spends the code the website sent back for a sign-in of this phone's own; it spends only with its verifier. */
    suspend fun redeem(code: String, verifier: String): AccountSignIn = api.send("POST", "/v1/connect-codes/redeem", Redeem(code, verifier))

    suspend fun registerPush(token: String, language: String) =
        api.order("PUT", "/v1/push/devices", wire.encodeToString(Phone.serializer(), Phone(token, "android", if (language == "tr") "tr" else "en")))

    /** Ends this phone's sign-in; the account forgets its token with it. */
    suspend fun signOut() = api.order("POST", "/v1/auth/signout")

    @Serializable
    private data class Phone(val token: String, val platform: String, val lang: String)
}

@Serializable
internal data class Redeem(val code: String, val verifier: String)

/** A pair for signing in on the website: its page is given the challenge, and its code spends only with the verifier. */
class Pkce(val verifier: String = NoticeSeal.base64url(ByteArray(32).also(SecureRandom()::nextBytes))) {
    val challenge: String = NoticeSeal.base64url(MessageDigest.getInstance("SHA-256").digest(verifier.encodeToByteArray()))

    /** The page that signs the person in and opens this app again with a code. */
    fun page(language: String) = "$WEBSITE${if (language == "tr") "/tr" else ""}/connect?challenge=$challenge"
}

/** The code of an `openrustbot://connect?code=…` link as the account writes it (`ABCDE-FGHJK`); none when it is not one. */
fun connectCode(link: String): String? {
    val uri = runCatching { URI(link.trim()) }.getOrNull()?.takeIf { it.scheme == LINK_SCHEME && it.host == "connect" } ?: return null
    val written = uri.rawQuery.orEmpty().split('&').firstOrNull { it.startsWith("code=") }?.substringAfter('=') ?: return null
    val code = runCatching { URLDecoder.decode(written, "UTF-8") }.getOrNull().orEmpty().uppercase().filter { it.isLetterOrDigit() }
    // No 0, 1, I, L or O, which look alike.
    return if (Regex("[A-HJKMNP-Z2-9]{10}").matches(code)) "${code.take(5)}-${code.drop(5)}" else null
}
