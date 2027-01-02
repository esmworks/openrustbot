package com.openrustbot.kit

import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import java.util.Base64
import javax.crypto.Cipher
import javax.crypto.spec.GCMParameterSpec
import javax.crypto.spec.SecretKeySpec

/** A notice's own words, opened on the phone. */
data class OpenedNotice(val title: String, val body: String, val chat: String?)

/**
 * The server seals a notice's words with a key this phone made for it, so what carries the notice to the phone only
 * ever has the sealed text.
 */
object NoticeSeal {
    const val KEY_LENGTH = 32
    private const val NONCE = 12
    private const val TAG = 16

    /**
     * Opens `sealed`: base64url of `0x01 ‖ nonce(12) ‖ AES-256-GCM ciphertext ‖ tag(16)`, the version byte also bound as
     * associated data so a later format cannot be read as this one.
     */
    fun open(sealed: String, key: ByteArray): OpenedNotice? = runCatching {
        val bytes = Base64.getUrlDecoder().decode(sealed)
        if (key.size != KEY_LENGTH || bytes.size < 1 + NONCE + TAG || bytes[0] != 1.toByte()) return null
        val cipher = Cipher.getInstance("AES/GCM/NoPadding")
        cipher.init(Cipher.DECRYPT_MODE, SecretKeySpec(key, "AES"), GCMParameterSpec(TAG * 8, bytes, 1, NONCE))
        cipher.updateAAD(byteArrayOf(1))
        val said = wire.parseToJsonElement(cipher.doFinal(bytes, 1 + NONCE, bytes.size - 1 - NONCE).decodeToString()).jsonObject
        fun word(name: String) = said[name]?.jsonPrimitive?.content
        OpenedNotice(word("t") ?: return null, word("b") ?: return null, word("c"))
    }.getOrNull()

    fun base64url(bytes: ByteArray): String = Base64.getUrlEncoder().withoutPadding().encodeToString(bytes)
}
