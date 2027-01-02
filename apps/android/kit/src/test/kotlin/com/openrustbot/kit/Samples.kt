package com.openrustbot.kit

import java.io.File
import kotlin.test.assertTrue

/** The feed of one scripted turn as the server writes it; the Rust and Swift sides read the same file. */
fun recorded(): List<String> = File(System.getProperty("sample.feed")).readLines().filter { it.isNotBlank() }

/** Applies one message of the server and fails when it could not be read. */
fun ChatStore.hear(json: String) {
    val before = unreadable.size
    apply(json)
    assertTrue(unreadable.size == before, "could not be read: ${unreadable.lastOrNull()}")
}

fun message(
    id: String, kind: String, at: Long, chat: String = "c1", rev: Long = at, text: String = "Done", turn: String? = null,
    nonce: String? = null, parts: String = """[{"kind":"text","text":"$text"}]""",
): String {
    val author = if (kind == "bot") """{"kind":"bot","id":"b1","name":"Claude"}""" else """{"kind":"person","id":"$kind","name":"Ada"}"""
    return """{"type":"message","rev":$rev,"message":{"id":"$id","chat":"$chat","author":$author,"parts":$parts,"createdAt":$at,""" +
        """"turn":${turn?.let { "\"$it\"" }},"clientNonce":${nonce?.let { "\"$it\"" }},"status":"done"}}"""
}

fun hello(rev: Long) = """{"type":"hello","rev":$rev,"minApp":"0.1.0","serverVersion":"0.1.0"}"""

const val STARTED = """{"type":"turn.started","chat":"c1","turn":"t1","bot":"b1"}"""
