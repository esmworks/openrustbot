package com.openrustbot.phone

import android.content.Context
import android.security.keystore.KeyGenParameterSpec
import android.security.keystore.KeyProperties
import android.util.AtomicFile
import android.util.Log
import com.openrustbot.kit.AccountSignIn
import com.openrustbot.kit.NoticeSeal
import com.openrustbot.kit.ServerList
import com.openrustbot.kit.StoreSnapshot
import kotlinx.coroutines.CoroutineScope
import kotlinx.coroutines.Dispatchers
import kotlinx.coroutines.SupervisorJob
import kotlinx.coroutines.launch
import java.io.File
import java.security.KeyStore
import java.security.SecureRandom
import javax.crypto.Cipher
import javax.crypto.KeyGenerator
import javax.crypto.SecretKey
import javax.crypto.spec.GCMParameterSpec

/**
 * What must not be read off this phone: the keys to the person's servers and the one their notices are sealed with. Each
 * is a file sealed with a key that never leaves the phone's own keystore.
 */
class Vault(context: Context) {
    private val folder = File(context.noBackupFilesDir, "vault").apply { mkdirs() }

    private fun key(): SecretKey {
        val store = KeyStore.getInstance("AndroidKeyStore").apply { load(null) }
        (store.getKey(ALIAS, null) as? SecretKey)?.let { return it }
        val made = KeyGenParameterSpec.Builder(ALIAS, KeyProperties.PURPOSE_ENCRYPT or KeyProperties.PURPOSE_DECRYPT)
            .setBlockModes(KeyProperties.BLOCK_MODE_GCM).setEncryptionPaddings(KeyProperties.ENCRYPTION_PADDING_NONE).setKeySize(256).build()
        return KeyGenerator.getInstance(KeyProperties.KEY_ALGORITHM_AES, "AndroidKeyStore").apply { init(made) }.generateKey()
    }

    /** None when there is nothing, or when the phone's keystore lost the key it was sealed with. */
    @Synchronized
    private fun read(name: String): ByteArray? = runCatching {
        val kept = AtomicFile(File(folder, name)).readFully()
        val cipher = Cipher.getInstance(CIPHER)
        cipher.init(Cipher.DECRYPT_MODE, key(), GCMParameterSpec(128, kept, 0, NONCE))
        cipher.updateAAD(name.encodeToByteArray())
        cipher.doFinal(kept, NONCE, kept.size - NONCE)
    }.getOrNull()

    @Synchronized
    private fun write(name: String, data: ByteArray) {
        val cipher = Cipher.getInstance(CIPHER)
        cipher.init(Cipher.ENCRYPT_MODE, key())
        cipher.updateAAD(name.encodeToByteArray())
        AtomicFile(File(folder, name)).put(cipher.iv + cipher.doFinal(data))
    }

    fun servers(): ServerList = read(SERVERS)?.let { ServerList.read(it.decodeToString()) } ?: ServerList()

    fun keep(servers: ServerList) = write(SERVERS, servers.write().encodeToByteArray())

    /** The key this phone's notices are sealed with, made when first asked for. */
    fun sealKey(): ByteArray = madeSealKey() ?: ByteArray(NoticeSeal.KEY_LENGTH).also {
        SecureRandom().nextBytes(it)
        write(SEAL, it)
    }

    fun madeSealKey(): ByteArray? = read(SEAL)?.takeIf { it.size == NoticeSeal.KEY_LENGTH }

    /** A phone that leaves its last server forgets the key, so a server it is paired with next gets a new one. */
    fun forgetSealKey() {
        File(folder, SEAL).delete()
    }

    /** This phone's sign-in to the openrustbot.com account, which its notices come through. */
    fun signIn(): AccountSignIn? = read(ACCOUNT)?.let { AccountSignIn.read(it.decodeToString()) }

    fun keep(signIn: AccountSignIn?) {
        if (signIn != null) write(ACCOUNT, signIn.write().encodeToByteArray()) else File(folder, ACCOUNT).delete()
    }

    /** What a sign-in begun on the website is finished with. Kept, as the system may end the app while the browser shows. */
    fun keepVerifier(verifier: String) = write(VERIFIER, verifier.encodeToByteArray())

    /** Given once: a code that comes with no sign-in begun here is someone else's. */
    fun takeVerifier(): String? = read(VERIFIER)?.decodeToString().also { File(folder, VERIFIER).delete() }

    private companion object {
        const val ALIAS = "phone"
        const val CIPHER = "AES/GCM/NoPadding"
        const val NONCE = 12
        const val SERVERS = "servers"
        const val SEAL = "seal"
        const val ACCOUNT = "account"
        const val VERIFIER = "verifier"
    }
}

/** The chats kept of each server, a file each, in the app's own space that no other app reads. */
class KeptChats(context: Context) {
    private val folder = File(context.noBackupFilesDir, "chats").apply { mkdirs() }
    private val writer = CoroutineScope(SupervisorJob() + Dispatchers.IO.limitedParallelism(1))

    private fun file(server: String) = AtomicFile(File(folder, "$server.json"))

    fun read(server: String): StoreSnapshot? = runCatching { StoreSnapshot.read(file(server).readFully().decodeToString()) }.getOrNull()

    /** Written one after another and past the session's end, so a server forgotten last stays forgotten. */
    fun write(server: String, kept: StoreSnapshot) {
        writer.launch { runCatching { file(server).put(kept.write().encodeToByteArray()) }.onFailure { Log.w("chats", "could not be kept", it) } }
    }

    fun forget(server: String) {
        writer.launch { file(server).delete() }
    }
}

/** Written whole or not at all, so an app ended halfway leaves what was there. */
private fun AtomicFile.put(data: ByteArray) {
    val out = startWrite()
    try {
        out.write(data)
        finishWrite(out)
    } catch (e: Exception) {
        failWrite(out)
        throw e
    }
}
