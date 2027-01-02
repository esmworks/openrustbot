package com.openrustbot.kit

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNull

class WordsTest {
    @Test fun marksBecomeWhatTheyStandFor() {
        assertEquals(
            listOf(Words("Say "), Words("this", bold = true), Words(" and "), Words("that", italic = true), Words(", "), Words("a*b", code = true), Words(" "), Words("no", struck = true)),
            inline("Say **this** and *that*, `a*b` ~~no~~"),
        )
        assertEquals(listOf(Words("all ", bold = true), Words("of", bold = true, italic = true), Words(" it", bold = true)), inline("**all *of* it**"))
        assertEquals(listOf(Words("a page", link = "https://a.example/x_(y)"), Words(".")), inline("[a page](https://a.example/x_(y))."))
        assertEquals(listOf(Words("see "), Words("https://a.example/b?c=1", link = "https://a.example/b?c=1"), Words(".")), inline("see https://a.example/b?c=1."))
    }

    @Test fun wordsThatAreNotMarkdownStayAsWritten() {
        for (text in listOf("2 * 3 * 4", "snake_case_name", "a [b] (c)", "`open", "**open", "5 ~ 6", "https is a word", "[a](b", "_", "*")) {
            assertEquals(text, inline(text).joinToString("") { it.text }, text)
        }
        assertEquals("*not*", inline("\\*not\\*").single().text)
    }

    @Test fun headingsListsAndRulesAreDrawnInTheWords() {
        val said = wordBlocks("# Title\n\n- one\n  * two\n- [x] done\n\n---\nend").single() as WordBlock.Said
        assertEquals(Words("Title", bold = true), said.words.first())
        assertEquals("Title\n\n• one\n  • two\n• ☑ done\n\n\nend", said.words.joinToString("") { it.text })
    }

    @Test fun tablesQuotesAndCodeStandApart() {
        val blocks = wordBlocks("Here:\n| A | B |\n|---|:-:|\n| 1 | x\\|y |\n| 2 |\n\n> said\n> more\n```rust\n| a | b |\n|---|---|\n```\nend")
        fun cell(text: String) = if (text.isEmpty()) emptyList() else listOf(Words(text))
        assertEquals(
            listOf(
                WordBlock.Said(cell("Here:")),
                WordBlock.Table(listOf(cell("A"), cell("B")), listOf(listOf(cell("1"), cell("x|y")), listOf(cell("2"), cell("")))),
                WordBlock.Quote(cell("said\nmore")),
                WordBlock.Code("| a | b |\n|---|---|"),
                WordBlock.Said(cell("end")),
            ),
            blocks,
        )
        assertEquals(listOf<WordBlock>(WordBlock.Code("let a;")), wordBlocks("```\nlet a;"), "a block still being written is code already")
    }

    @Test fun aListsLineHasNoMarks() {
        assertEquals("Title said this A B", unmarked("# Title\n> said\n\n**this**\n| A | B |\n|--|--|\n| 1 | 2 |"))
    }

    @Test fun onlyWebAndMailAddressesAreOpened() {
        assertEquals("https://a.example", webLink(" https://a.example"))
        assertEquals("mailto:a@b.example", webLink("mailto:a@b.example"))
        for (link in listOf("file:///etc/hosts", "intent://x#Intent;end", "javascript:1", "https://", "notes.txt", "mailto:", "tel:1")) assertNull(webLink(link), link)
    }

    @Test fun aFormsTotalReadsNumbersAsPeopleWriteThem() {
        assertEquals("2501.5", sum(listOf("1.250,75", "1,250.75", "", "x")).toPlainString())
        assertEquals("100", sum(listOf("100")).toPlainString())
        assertNull(number("1e999999999"))
    }

    @Test fun aCardSendsWhatWasPickedInItsOwnOrderAndWhatFieldsBeginWith() {
        val question = CardSpecQuestion(listOf(CardQuestion(id = "q", question = "?", options = listOf(CardOption("1", "a"), CardOption("2", "b")), multiple = true), CardQuestion(id = "w", question = "?")))
        assertEquals(
            listOf(CardValue("q", listOf("1", "2")), CardValue("w", listOf("hi"))),
            question.values(CardAnswers(mapOf("q" to linkedSetOf("2", "gone", "1")), mapOf("w" to "hi"))),
        )
        val form = CardSpecForm("F", listOf(FormField("on", FieldKind.Checkbox, "On"), FormField("n", FieldKind.Counter, "N", min = 2), FormField("t", FieldKind.Text, "T", value = "x")))
        assertEquals(listOf("no", "2", "y"), form.values(CardAnswers(written = mapOf("t" to "y"))).map { it.values.single() })
    }

    @Test fun whoWaitsForThePersonComesFirst() {
        fun bot(id: String, group: String? = null, owner: String? = null, archived: Boolean? = null) = Bot(id = id, name = "Bot $id", group = group, owner = owner, archived = archived)
        val store = ChatStore { 0 }
        store.setMe("me")
        store.setCatalog(
            listOf(bot("own"), bot("asks"), bot("pin"), bot("filed", "f"), bot("theirs", owner = "other"), bot("gone", archived = true)),
            groups = listOf(Group(id = "f", name = "Folder", position = 0)),
            chats = listOf(Chat(id = "c", title = "", bot = "asks")),
            places = listOf(BotPlace("pin", true, 0)),
        )
        store.putCard(Card(id = "k", chat = "c", turn = "t", bot = "asks", spec = CardSpecQuestion(emptyList()), state = CardState.Pending, createdAt = 1))
        val list = store.state.value.sections("")
        assertEquals(listOf("asks"), list.waiting.map { it.id })
        assertEquals(listOf("pin"), list.pinned.map { it.id })
        assertEquals(listOf(listOf("filed"), listOf("own"), listOf("theirs")), list.sections.map { s -> s.second.map { it.id } })
        assertEquals(listOf("own"), store.state.value.sections("bot own").sections.flatMap { it.second }.map { it.id })
    }

    @Test fun anApprovalInAnotherPersonsChatIsTheirs() {
        val store = ChatStore { 0 }
        store.setMe("me")
        store.setCatalog(emptyList(), chats = listOf(Chat(id = "c", title = "", bot = "b", owner = "ada"), Chat(id = "mine", title = "", bot = "b", owner = "me")))
        fun card(chat: String, question: String) = Card(id = "k", chat = chat, turn = "t", bot = "b", spec = CardSpecQuestion(listOf(CardQuestion(question, "?"))), state = CardState.Pending, createdAt = 1)
        assertEquals("ada", store.state.value.othersToAnswer(card("c", "approval")))
        assertNull(store.state.value.othersToAnswer(card("c", "day")))
        assertNull(store.state.value.othersToAnswer(card("mine", "approval")))
    }

    @Test fun aRoutinesRunIsToldOnceAndAsGoingUntilAnswered() {
        fun m(id: String, author: Author, event: ChatEvent? = null) = ChatMessage(id = id, chat = "c", author = author, parts = emptyList(), createdAt = 1, status = MessageStatus.Done, event = event)
        val run = ChatEventRoutineRun("r", "run1", "Morning")
        val list = listOf(m("a", AuthorSystem, run), m("b", AuthorSystem, run))
        assertEquals(mapOf("a" to (Mark.RunGoing to "Morning")), marks(list, live = true))
        assertEquals(Mark.RunDone, marks(list + m("x", AuthorBot("b", "B")), live = true)["a"]?.first)
    }
}
