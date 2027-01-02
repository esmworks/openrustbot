package com.openrustbot.kit

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNull
import kotlin.test.assertTrue

class TurnPiecesTest {
    private fun words(m: ChatMessage) = m.parts.mapNotNull {
        when (it) {
            is PartText -> it.text
            is PartFile -> "(${it.name})"
            else -> null
        }
    }.joinToString(" | ")

    private fun said(rows: ChatRows) = rows.messages.map { "${it.id}: ${words(it)}" }

    @Test fun whatComesWhileABotWorksStandsWhereItCameWhileItRunsAndAfter() {
        val store = ChatStore { 0 }.also { it.select("c1") }
        fun write(text: String) = store.hear("""{"type":"delta","chat":"c1","turn":"t1","text":"$text"}""")
        fun place(id: String) = store.hear("""{"type":"turn.placed","chat":"c1","turn":"t1","message":"$id"}""")
        fun step(id: String) = store.hear("""{"type":"tool","chat":"c1","turn":"t1","id":"$id","name":"Bash","status":"completed"}""")
        val picture = """[{"kind":"file","id":"f","name":"a.png","mime":"image/png","size":1}]"""
        store.hear(message("ask", "x", 1, text = "go"))
        store.hear(STARTED)
        write("Starting.")
        step("s1")
        store.hear(message("p1", "bot", 2, parts = picture))
        place("p1")
        step("s2")
        store.hear(message("p2", "bot", 3, parts = picture))
        place("p2")
        write("Look at")
        store.hear(message("also", "x", 4, text = "and this"))
        place("also")
        write(" these.")
        write("\\n\\nThat too.")
        assertEquals(listOf("ask: go", "~0: Starting.", "p1: (a.png)", "p2: (a.png)", "~2: Look at these.", "also: and this"), said(store.state.value.rows { false }))
        assertEquals(listOf<Part>(PartText("That too.")), store.state.value.liveRest)

        // Saved, it reads the same; the first piece has the button that opens the steps, and the line of what is new
        // stands over the words before the new picture.
        val parts = wire.encodeToString(kotlinx.serialization.builtins.ListSerializer(PartSerializer), store.state.value.live!!.parts)
        store.hear(message("answer", "bot", 5, parts = parts, turn = "t1"))
        assertNull(store.state.value.live)
        val rows = store.state.value.rows { false }
        assertEquals(listOf("ask: go", "answer~0: Starting.", "p1: (a.png)", "p2: (a.png)", "answer~2: Look at these.", "also: and this", "answer: That too."), said(rows))
        assertEquals(setOf("answer~0"), rows.folding)
        assertEquals("answer~0", rows.lineOver("p1"))
        assertEquals("p2", rows.lineOver("p2"))
        assertTrue("answer~1" in store.state.value.rows { it == "t1" }.messages.map { it.id }, "opened, the step between the pictures shows")
        store.hear("""{"type":"messages.deleted","rev":9,"chat":"c1","ids":["also"]}""")
        assertEquals("answer: Look at these. | That too.", said(store.state.value.rows { false }).last())
    }

    @Test fun wordsWrittenAfterTheAnswersLastLeaveNoEmptyReply() {
        val store = ChatStore { 0 }.also { it.select("c1") }
        store.hear(message("late", "x", 1, text = "more"))
        store.hear(message("answer", "bot", 2, parts = """[{"kind":"text","text":"Done."},{"kind":"message","id":"late"}]""", turn = "t1"))
        assertEquals(listOf("answer~0: Done.", "late: more"), said(store.state.value.rows { false }))
    }

    @Test fun codeBeingWrittenIsNotCutInTwo() {
        var parts: List<Part> = listOf(PartText("```\nlet a;"))
        parts = TurnPieces.place("m", parts)
        parts = TurnPieces.add("\n\nlet b;\n```", parts)
        parts = TurnPieces.add("\n\nDone.", parts)
        assertEquals(listOf(PartText("```\nlet a;\n\nlet b;\n```"), PartMessage("m"), PartText("Done.")), parts)
        assertEquals(1, TurnPieces.place("m", listOf(PartThought("hm", 1))).size, "nothing is written yet")
    }
}
