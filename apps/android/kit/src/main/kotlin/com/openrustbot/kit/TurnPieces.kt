package com.openrustbot.kit

/** What the open chat draws, from top to bottom. */
data class ChatRows(
    /** The saved messages. A turn's earlier piece is a row of its own, with the time of the message it stands over. */
    val messages: List<ChatMessage>,
    /** The rows that have the button opening their turn's steps: a turn's first one. */
    val folding: Set<String>,
    /** The first piece that stands over a message, by the message. */
    private val over: Map<String, String>,
) {
    /** The row the line over the first new message belongs above: what a turn wrote before a new picture is new too. */
    fun lineOver(id: String) = over[id] ?: id
}

/**
 * A bot's turn drawn in pieces around the messages that came while it ran: the person's words written meanwhile, a
 * picture the bot sent. The turn is one message, saved at its end after all of those, so drawn whole it stood under
 * them. Its parts say where each came. The rules match the server's (`crates/protocol/src/turn_parts.rs`).
 */
internal object TurnPieces {
    /** `parts` with the place of the saved message `id` after what the turn wrote so far; none when nothing is yet. */
    fun place(id: String, parts: List<Part>): List<Part> {
        val mark = PartMessage(id)
        // A thought still open goes on after the message, and stays last.
        val last = parts.indexOfLast { it !is PartThought || it.endedAt != null }
        if (mark in parts || last < 0) return parts
        return parts.subList(0, last + 1) + mark + parts.subList(last + 1, parts.size)
    }

    /**
     * Adds words to the turn's answer. A message that came in the middle of a paragraph or a code block does not cut it
     * in two: the text goes on before the message until the next paragraph.
     */
    fun add(words: String, parts: List<Part>): List<Part> {
        val last = parts.indexOfLast { it !is PartMessage }
        val text = parts.getOrNull(last) as? PartText ?: return parts + PartText(words)
        val goesOn = last == parts.size - 1 || !words.startsWith("\n\n") || inCode(text.text)
        if (!goesOn) return parts + PartText(words.trimStart('\n'))
        return parts.toMutableList().also { it[last] = PartText(text.text + words) }
    }

    private fun inCode(text: String) =
        text.lineSequence().map { it.trimStart(' ', '\t') }.count { it.startsWith("```") || it.startsWith("~~~") } % 2 == 1

    class Piece(val message: String, val parts: List<Part>)

    /** What the turn wrote before each message of `known`, and what it wrote after the last of them. */
    fun divide(parts: List<Part>, known: (String) -> Boolean): Pair<List<Piece>, List<Part>> {
        val before = mutableListOf<Piece>()
        var piece = mutableListOf<Part>()
        for (part in parts) {
            if (part is PartMessage && known(part.id)) {
                before += Piece(part.id, piece)
                piece = mutableListOf()
            } else {
                piece += part
            }
        }
        return before to piece
    }

    /** Whether a piece shows anything, with its `steps` or without. */
    private fun shows(parts: List<Part>, steps: Boolean) = parts.any {
        when (it) {
            is PartText -> it.text.isNotBlank()
            is PartFile, is PartCard -> true
            is PartTool -> steps
            is PartThought -> steps && it.text.isNotEmpty()
            else -> false
        }
    }

    /**
     * The chat's `messages` in the order they are drawn, a turn's earlier pieces each just before the message that came
     * after it, those of the running turn too. `open`: whether a turn shows its steps.
     */
    fun laid(messages: List<ChatMessage>, live: LiveTurn?, open: (String) -> Boolean): ChatRows {
        val known = messages.associateBy { it.id }
        val before = HashMap<String, MutableList<ChatMessage>>()
        val folding = HashSet<String>()

        /** The first of the pieces that shows anything. */
        fun put(pieces: List<Piece>, id: String, turn: String, author: Author): String? {
            var first: String? = null
            pieces.forEachIndexed { n, piece ->
                val next = known[piece.message]
                if (next != null && shows(piece.parts, open(turn))) {
                    val row = "$id~$n"
                    before.getOrPut(next.id) { mutableListOf() } +=
                        ChatMessage(id = row, chat = next.chat, author = author, parts = piece.parts, createdAt = next.createdAt, turn = turn, status = MessageStatus.Done)
                    first = first ?: row
                }
            }
            return first
        }

        val rows = mutableListOf<ChatMessage>()
        for (whole in messages) {
            if (whole.author !is AuthorBot) {
                rows += whole
                continue
            }
            var m = whole
            var first: String? = null
            if (whole.parts.any { it is PartMessage }) {
                val turn = whole.turn ?: whole.id
                val (pieces, rest) = divide(whole.parts, known::containsKey)
                first = put(pieces, whole.id, turn, whole.author)
                // Nothing came after the last message: the turn ends over it.
                val ended = first != null && !shows(rest, open(turn)) && m.status == MessageStatus.Done && m.reaction == null
                m = m.copy(parts = if (ended) emptyList() else rest)
            }
            if (Focus.hides(whole.parts)) folding += first ?: whole.id
            if (first == null || m.parts.isNotEmpty() || m.status != MessageStatus.Done || m.reaction != null) rows += m
        }
        if (live != null) put(divide(live.parts, known::containsKey).first, "", live.turn, AuthorBot(live.bot, live.bot))

        val over = HashMap<String, String>()
        val laid = rows.flatMap { m ->
            val pieces = before[m.id].orEmpty()
            pieces.firstOrNull()?.let { over[m.id] = it.id }
            pieces + m
        }
        return ChatRows(laid, folding, over)
    }
}

/**
 * What a chat shows of a bot's turn: its words, its cards and its files. Tool calls and thinking are how the bot worked,
 * so they are folded away and open with one press. The rules match the desktop's (`apps/desktop/src/focus.rs`).
 */
object Focus {
    /** Whether the part stays when the turn is folded. */
    fun keeps(part: Part) = part is PartCard || part is PartFile || part is PartText || part is PartProof

    /** Whether folding hides anything worth opening. */
    fun hides(parts: List<Part>) = parts.any { it is PartTool || (it is PartThought && it.text.isNotBlank()) }

    /** The step a running turn is at: the last tool call while it runs, until words or a card come after it. */
    fun step(parts: List<Part>): String? {
        val at = parts.indexOfLast { it is PartTool }
        val tool = parts.getOrNull(at) as? PartTool ?: return null
        val answered = parts.drop(at + 1).any { (it is PartText && it.text.isNotBlank()) || it is PartCard || it is PartFile }
        if (tool.status != ToolStatus.Running || answered) return null
        return tool.title?.trim()?.ifEmpty { null } ?: tool.name
    }
}
