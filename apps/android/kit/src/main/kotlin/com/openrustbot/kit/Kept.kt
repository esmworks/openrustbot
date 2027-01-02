package com.openrustbot.kit

import kotlinx.serialization.Serializable

/**
 * What a store keeps on this phone between starts, so the bots and chats show at once and can be read without a
 * network. The feed then asks only for what changed since `lastRev`; the server's log brings deletions as events too,
 * so nothing removed meanwhile stays.
 */
@Serializable
data class StoreSnapshot(
    val version: Int,
    val lastRev: Long,
    val me: Person? = null,
    val people: List<PersonInfo>,
    val bots: List<Bot>,
    val groups: List<Group>,
    val chats: List<Chat>,
    val routines: List<Routine>,
    val places: List<BotPlace>,
    val cards: List<Card>,
    val messages: Map<String, List<ChatMessage>>,
    val drafts: Map<String, String>,
    val cardAnswers: Map<String, CardAnswers>,
    val unread: Set<String>,
    /** When each chat left with something unread was last read. */
    val reads: Map<String, Long>,
) {
    companion object {
        /** Changed when the snapshot's shape changes, so an older one is dropped rather than misread. */
        const val VERSION = 1

        /** None for one of another version, or that cannot be read. */
        fun read(json: String): StoreSnapshot? = runCatching { wire.decodeFromString<StoreSnapshot>(json) }.getOrNull()?.takeIf { it.version == VERSION }
    }

    fun write(): String = wire.encodeToString(serializer(), this)
}

/** What the person picked and wrote on a waiting card and has not sent yet, by question or field. */
@Serializable
data class CardAnswers(val chosen: Map<String, Set<String>> = emptyMap(), val written: Map<String, String> = emptyMap())

/** The questions and fields whose answer is a secret (a password, a one-time code). */
internal val CardSpec.secrets: Set<String>
    get() = when (this) {
        is CardSpecQuestion -> questions.filter { it.secret == true }.mapTo(HashSet()) { it.id }
        is CardSpecForm -> fields.filter { it.secret == true }.mapTo(HashSet()) { it.id }
        else -> emptySet()
    }

/**
 * A message whose sending failed here. The server may have it all the same: the connection can break after the message
 * went and before the answer came. `files` are the ids the phone gave the files picked for it.
 */
data class Unsent(val chat: String, val nonce: String, val text: String, val files: List<String> = emptyList(), val replyTo: String? = null) {
    /**
     * `draft` without this message's words where they were put back, with what was written since left as it is; none
     * when they are not there as they were sent.
     */
    fun takenOut(draft: String): String? {
        if (text.isEmpty()) return draft
        val all = draft.trim()
        return when {
            all == text -> ""
            all.startsWith("$text\n\n") -> all.drop(text.length + 2)
            all.endsWith("\n\n$text") -> all.dropLast(text.length + 2)
            "\n\n$text\n\n" in all -> all.replaceFirst("\n\n$text\n\n", "\n\n")
            else -> null
        }
    }
}
