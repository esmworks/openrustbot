package com.openrustbot.kit

import kotlinx.serialization.KSerializer
import kotlinx.serialization.SerializationException
import kotlinx.serialization.descriptors.SerialDescriptor
import kotlinx.serialization.descriptors.buildClassSerialDescriptor
import kotlinx.serialization.encoding.Decoder
import kotlinx.serialization.encoding.Encoder
import kotlinx.serialization.json.Json
import kotlinx.serialization.json.JsonDecoder
import kotlinx.serialization.json.JsonEncoder
import kotlinx.serialization.json.JsonObject
import kotlinx.serialization.json.JsonPrimitive
import kotlinx.serialization.json.jsonObject
import kotlinx.serialization.json.jsonPrimitive
import kotlin.reflect.KClass

/** How the contract is read and written: a field this app does not know is passed over, and one left empty is not sent. */
val wire = Json {
    ignoreUnknownKeys = true
    explicitNulls = false
}

/** One alternative of a tagged union: the word its tag holds, and the class that holds the rest. */
class Case<T : Any>(val word: String, val type: KClass<T>, val serializer: KSerializer<T>)

/**
 * Reads and writes a tagged union of the contract. A tag this app does not know becomes the union's own `Unknown`, so
 * a newer server's message does not stop the feed.
 */
abstract class TaggedSerializer<T : Any>(
    name: String,
    private val tag: String,
    cases: () -> List<Case<out T>>,
    private val unknown: (String) -> T,
    private val unknownTag: (T) -> String?,
) : KSerializer<T> {
    // Made when first used: a union may hold itself through its parts, whose serializers are not there yet when this is.
    private val cases by lazy(cases)
    private val byWord by lazy { this.cases.associateBy { it.word } }
    private val byType by lazy { this.cases.associateBy { it.type } }

    override val descriptor: SerialDescriptor = buildClassSerialDescriptor("com.openrustbot.kit.$name")

    override fun deserialize(decoder: Decoder): T {
        val json = decoder as? JsonDecoder ?: throw SerializationException("only JSON is read")
        val fields = json.decodeJsonElement().jsonObject
        val word = fields[tag]?.jsonPrimitive?.content ?: throw SerializationException("no \"$tag\" in ${descriptor.serialName}")
        val case = byWord[word] ?: return unknown(word)
        return json.json.decodeFromJsonElement(case.serializer, fields)
    }

    override fun serialize(encoder: Encoder, value: T) {
        val json = encoder as? JsonEncoder ?: throw SerializationException("only JSON is written")
        val unread = unknownTag(value)
        if (unread != null) return json.encodeJsonElement(JsonObject(mapOf(tag to JsonPrimitive(unread))))
        @Suppress("UNCHECKED_CAST")
        val case = byType[value::class] as Case<T>? ?: throw SerializationException("${value::class} is not in ${descriptor.serialName}")
        val fields = json.json.encodeToJsonElement(case.serializer, value).jsonObject
        json.encodeJsonElement(JsonObject(mapOf(tag to JsonPrimitive(case.word)) + fields))
    }
}
