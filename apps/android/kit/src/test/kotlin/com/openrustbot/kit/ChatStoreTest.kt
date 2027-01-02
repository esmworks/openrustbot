package com.openrustbot.kit

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNotNull
import kotlin.test.assertNull
import kotlin.test.assertTrue

class ChatStoreTest {
    private fun store(at: Long = 0, open: String? = "c1") = ChatStore { at }.also { if (open != null) it.select(open) }
    private val ChatStore.now get() = state.value

    @Test fun theRecordedFeedIsReadWhole() {
        val store = store()
        recorded().forEach(store::hear)
        assertNull(store.now.live)
        assertEquals(3, store.now.lastRev)
        assertEquals(3, store.now.messages.size)
        assertEquals(MessageStatus.Done, store.now.messages[1].status)
        assertEquals(MessageStatus.Interrupted, store.now.messages[2].status)
        assertEquals("t2", store.now.resumableTurn)
    }

    @Test fun whatIsReadIsWrittenTheSame() {
        for (line in recorded()) {
            val read = wire.decodeFromString<ServerMsg>(line)
            assertEquals(read, wire.decodeFromString<ServerMsg>(wire.encodeToString(ServerMsgSerializer, read)))
        }
        assertEquals("""{"type":"subscribe","since":4}""", wire.encodeToString(ClientMsgSerializer, ClientMsgSubscribe(since = 4)))
        assertEquals("""{"type":"subscribe"}""", wire.encodeToString(ClientMsgSerializer, ClientMsgSubscribe()))
    }

    @Test fun aThoughtGrowsUntilWordsOrAStepEndIt() {
        val store = store()
        store.hear(STARTED)
        store.hear("""{"type":"thought","chat":"c1","turn":"t1","text":"They ask ","at":10}""")
        store.hear("""{"type":"thought","chat":"c1","turn":"t1","text":"for two.","at":11}""")
        assertEquals(listOf<Part>(PartThought("They ask for two.", 10)), store.now.live?.parts)
        store.hear("""{"type":"delta","chat":"c1","turn":"t1","text":"Two."}""")
        store.hear("""{"type":"thought","chat":"c1","turn":"t1","text":"Now look.","at":20}""")
        store.hear("""{"type":"tool","chat":"c1","turn":"t1","id":"x","name":"Bash","status":"running"}""")
        val parts = store.now.live!!.parts
        assertEquals(4, parts.size)
        assertNotNull((parts[0] as PartThought).endedAt)
        assertEquals(PartText("Two."), parts[1])
        assertNotNull((parts[2] as PartThought).endedAt)
        store.hear("""{"type":"thought","chat":"c1","turn":"t0","text":"Late","at":30}""")
        assertEquals(4, store.now.live?.parts?.size, "a turn this phone does not know takes no thought")
    }

    @Test fun aBotsQuickAnswersStandUntilAnyoneWritesAgain() {
        val store = store()
        store.hear(message("m1", "bot", 1, parts = """[{"kind":"text","text":"Which?"},{"kind":"replies","options":["The first","Both"]}]"""))
        assertEquals(listOf("The first", "Both"), store.now.quickAnswers)
        store.hear(STARTED)
        assertTrue(store.now.quickAnswers.isEmpty())
    }

    @Test fun aFileBeingWrittenShowsUntilItsStepEnds() {
        val store = store()
        store.hear(STARTED)
        store.hear("""{"type":"tool","chat":"c1","turn":"t1","id":"x","name":"Write","status":"running"}""")
        store.hear("""{"type":"writing","chat":"c1","turn":"another","id":"x","path":"a.txt","lines":9,"text":"no"}""")
        assertNull(store.now.live?.writing)
        store.hear("""{"type":"writing","chat":"c1","turn":"t1","id":"x","path":"a.txt","lines":2,"text":"one\ntwo"}""")
        assertEquals(2, store.now.live?.writing?.lines)
        store.hear("""{"type":"tool","chat":"c1","turn":"t1","id":"x","name":"Write","status":"completed"}""")
        assertNull(store.now.live?.writing)
    }

    @Test fun theLiveTurnGrowsAndGivesWayToTheSavedMessage() {
        val store = store()
        recorded().take(7).forEach(store::hear)
        val live = store.now.live!!
        assertEquals(3, live.parts.size)
        assertEquals(ToolStatus.Completed, (live.parts[1] as PartTool).status)
        assertEquals("dünya", (live.parts[2] as PartText).text)
        recorded().drop(7).forEach(store::hear)
        assertTrue(store.now.lives.isEmpty())
    }

    private val question = """{"type":"card","rev":4,"card":{"id":"k1","chat":"c1","turn":"t1","bot":"b1","spec":{"kind":"question","questions":[{"id":"q1","question":"Hangi gün?","options":[{"id":"1","label":"Cuma"}]}]},"state":"pending","createdAt":1}}"""

    @Test fun aCardShowsInItsTurnAndWaitsUntilAnswered() {
        val store = store()
        store.hear(STARTED)
        store.hear(question)
        assertEquals(listOf<Part>(PartCard("k1")), store.now.live?.parts)
        assertEquals("k1", store.now.waitingCard?.id)
        store.hear(question.replace("pending", "answered"))
        assertEquals(1, store.now.live?.parts?.size)
        assertNull(store.now.waitingCard)
        assertEquals(4, store.now.lastRev)
    }

    @Test fun aWaitingCardNoMessageHoldsIsStillShownButNeverTwice() {
        val store = store()
        store.hear(question)
        assertEquals(listOf("k1"), store.now.unplacedCards(store.now.messages).map { it.id })
        store.hear(STARTED)
        store.hear(question)
        assertTrue(store.now.unplacedCards(store.now.messages).isEmpty())
    }

    @Test fun aStepKeepsItsTitleAndSaysWhyItFailed() {
        val store = store()
        store.hear(STARTED)
        store.hear("""{"type":"tool","chat":"c1","turn":"t1","id":"x","name":"Bash","status":"running","title":"ls"}""")
        store.hear("""{"type":"tool","chat":"c1","turn":"t1","id":"x","name":"Bash","status":"failed","error":"ls: nope"}""")
        assertEquals(listOf<Part>(PartTool("x", "Bash", ToolStatus.Failed, "ls", "ls: nope")), store.now.live?.parts)
    }

    @Test fun anAppOlderThanTheServerAsksForIsToldToUpdate() {
        assertTrue(versionOlder("0.9.3", "0.10.0"))
        assertTrue(versionOlder("0.37", "0.37.1"))
        assertFalse(versionOlder("0.37.0", "0.37.0"))
        assertFalse(versionOlder("1.0.0-beta", "0.99.0"))
        assertFalse(versionOlder("", "9.0.0"))
        val store = store()
        assertNull(store.now.needsNewerApp("0.1.0"))
        store.hear("""{"type":"hello","rev":0,"minApp":"0.40.0","serverVersion":"0.40.0"}""")
        assertEquals("0.40.0", store.now.needsNewerApp("0.39.2"))
        assertNull(store.now.needsNewerApp("0.40.0"))
    }

    @Test fun thePendingCopyGoesWhenTheServerSavesIt() {
        val store = store()
        store.addPending(ChatMessage(id = "local", chat = "c1", author = AuthorPerson("p1", "Ada"), parts = listOf(PartText("Merhaba")), createdAt = 0, clientNonce = "n1", status = MessageStatus.Done))
        assertEquals(1, store.now.pending.size)
        store.hear(recorded()[1])
        assertTrue(store.now.pending.isEmpty())
        assertEquals(1, store.now.messages.size)
    }

    @Test fun everyChatKeepsItsMessagesForWhenItIsOpened() {
        val store = store(open = "c2")
        recorded().forEach(store::hear)
        assertTrue(store.now.messages.isEmpty())
        store.select("c1")
        assertEquals(3, store.now.messages.size)
        assertEquals(3, store.now.lastRev)
    }

    @Test fun theListFollowsBotGroupAndChatEvents() {
        val store = store()
        store.hear("""{"type":"group","rev":1,"group":{"id":"g","name":"İş","position":1}}""")
        store.hear("""{"type":"group","rev":2,"group":{"id":"h","name":"Ev","position":0}}""")
        store.hear("""{"type":"bot","rev":3,"bot":{"id":"b","name":"Ada","group":"g","avatar":"🦉"}}""")
        store.hear("""{"type":"chat","rev":4,"chat":{"id":"c","title":"Ada","bot":"b"}}""")
        store.hear("""{"type":"bot","rev":5,"bot":{"id":"b","name":"Ada","archived":true}}""")
        store.hear("""{"type":"group.deleted","rev":6,"id":"g"}""")
        assertEquals(listOf("h"), store.now.groups.map { it.id })
        assertEquals(listOf(Bot(id = "b", name = "Ada", archived = true)), store.now.bots)
        assertEquals(listOf("c"), store.now.chats.map { it.id })
        assertEquals(6, store.now.lastRev)
    }

    @Test fun pinnedBotsAndTheirOrderFollowThePlacesEvent() {
        val store = store()
        val bots = listOf("a", "b", "c", "d").map { Bot(id = it, name = it) }
        store.setCatalog(bots, places = listOf(BotPlace("c", true, 0)))
        store.hear("""{"type":"places","rev":1,"person":"p","places":[{"bot":"d","pinned":true,"position":1},{"bot":"b","position":2}]}""")
        assertEquals(listOf(false, false, true, true), bots.map { store.now.isPinned(it.id) })
        assertEquals(listOf("c", "d", "b", "a"), store.now.inOrder(bots).map { it.id })
    }

    @Test fun unknownEventsAndValuesDoNotStopTheFeed() {
        val store = store()
        store.hear("""{"type":"reaction.added","rev":9}""")
        store.hear("""{"type":"turn.snapshot","chat":"c1","turn":"t","bot":"b","parts":[{"kind":"image","hash":"x"},{"kind":"tool","id":"a","name":"Bash","status":"queued"}]}""")
        assertEquals(listOf(PartUnknown("image"), PartTool("a", "Bash", ToolStatus("queued"))), store.now.live?.parts)
    }

    @Test fun aWordThatCannotBeReadIsNotedAndTheNextIsStillTaken() {
        val store = store()
        store.apply(listOf(Result.failure(IllegalStateException("broken")), Result.success(wire.decodeFromString(message("m", "bot", 5)))))
        assertEquals(listOf("broken"), store.unreadable.toList())
        assertEquals(1, store.now.messages.size)
    }

    @Test fun everyChatKeepsItsNewestLineForTheList() {
        val store = store(at = 1, open = "c2")
        recorded().forEach(store::hear)
        assertEquals("m3", store.now.latest["c1"]?.id)
        assertEquals(setOf("c1"), store.now.unread)
        store.select("c1")
        assertTrue(store.now.unread.isEmpty())
        store.hear("""{"type":"messages.deleted","rev":4,"chat":"c1","ids":["m3"]}""")
        assertNull(store.now.latest["c1"])
    }

    @Test fun whatWasReadStaysReadWhenTheFeedBringsItAgain() {
        var at = 1L
        val store = ChatStore { at }
        recorded().forEach(store::hear)
        at = 10_000
        store.select("c1")
        store.select("c2")
        recorded().forEach(store::hear)
        assertTrue(store.now.unread.isEmpty())
    }

    @Test fun whatWasWrittenBeforeTheAppStartedIsNotNew() {
        val store = store(at = 10_000, open = null)
        recorded().forEach(store::hear)
        assertEquals("m3", store.now.latest["c1"]?.id)
        assertTrue(store.now.unread.isEmpty())
    }

    @Test fun aChatLeftForTheListGetsNewWordsMarked() {
        val store = store(at = 1)
        store.hide("c1")
        store.hear(message("m9", "bot", 60_000))
        assertEquals(setOf("c1"), store.now.unread)
        store.select("c1")
        assertTrue(store.now.unread.isEmpty())
    }

    @Test fun theListIsCaughtUpOnceTheSavedChangesUpToHelloHaveCome() {
        val store = store()
        store.hear(hello(3))
        for (line in recorded().filter { "\"hello\"" !in it }) {
            assertTrue(!store.now.caughtUp || store.now.lastRev == 3L)
            store.hear(line)
        }
        assertTrue(store.now.caughtUp)
    }

    @Test fun theFeedBringingThePastAgainLeavesTheBotsReadFromTheServer() {
        fun bot(face: String) = Bot(id = "b1", name = "Kahya", avatar = face)
        val store = store()
        store.setCatalog(listOf(bot("new")))
        store.hear(hello(5))
        store.apply(ServerMsgBot(1, bot("first")))
        assertEquals("new", store.now.bots.single().avatar)
        assertTrue(store.now.catalogStale)
        store.apply(ServerMsgBot(5, bot("newer")))
        assertTrue(store.now.caughtUp)
        assertEquals("newer", store.now.bots.single().avatar)
        store.setCatalog(store.now.bots)
        assertFalse(store.now.catalogStale)
    }

    @Test fun aDeletedChatLeavesNothingBehind() {
        val store = store()
        store.putChat(Chat(id = "c1", title = "One", bot = "b1"))
        store.hear(message("m1", "bot", 5))
        store.hear(question)
        store.keepDraft("c9", "stays")
        store.hear("""{"type":"chats.deleted","person":"me","rev":9,"chats":["c1"]}""")
        assertTrue(store.now.chats.isEmpty() && store.now.saved.isEmpty() && store.now.cards.isEmpty() && store.now.latest.isEmpty())
        assertEquals("stays", store.takeDraft("c9"))
    }

    @Test fun aDraftStaysWithItsChatUntilItIsOpenedAgain() {
        val store = store()
        store.keepDraft("a", "half a thought")
        store.keepDraft("b", "   ")
        assertEquals("", store.takeDraft("b"))
        assertEquals("half a thought", store.takeDraft("a"))
        assertEquals("", store.takeDraft("a"), "taken once: the field holds it now")
        store.keepDraft("b", "half a thought  ")
        store.addToDraft("b", "not sent")
        assertEquals("half a thought\n\nnot sent", store.takeDraft("b"))
    }

    private fun form(state: String) =
        """{"type":"card","rev":${if (state == "pending") 1 else 2},"card":{"id":"k1","chat":"c1","turn":"t1","bot":"b1","spec":{"kind":"form","title":"Sign in","fields":[{"id":"user","kind":"text","label":"User"},{"id":"pass","kind":"text","label":"Password","secret":true}]},"state":"$state","createdAt":1}}"""

    @Test fun whatWasFilledInOnACardStaysUntilItIsAnsweredWithoutItsSecrets() {
        val store = store()
        store.hear(hello(1))
        store.hear(form("pending"))
        val card = store.now.cards.getValue("k1")
        store.keepAnswers(card, CardAnswers(written = mapOf("user" to "ada", "pass" to "hunter2")))
        assertEquals(CardAnswers(written = mapOf("user" to "ada")), store.now.cardAnswers["k1"])

        val kept = store.snapshot(null, emptyList())!!.write()
        assertFalse("hunter2" in kept)
        val again = store()
        again.restore(StoreSnapshot.read(kept)!!)
        assertEquals(mapOf("user" to "ada"), again.now.cardAnswers["k1"]?.written)
        store.keepAnswers(card, CardAnswers(written = mapOf("pass" to "hunter2")))
        assertNull(store.now.cardAnswers["k1"])
        again.hear(form("answered"))
        assertNull(again.now.cardAnswers["k1"])
    }

    @Test fun aSecretBeingTypedForACardIsNeverKept() {
        val store = store()
        store.hear("""{"type":"card","rev":1,"card":{"id":"k1","chat":"c1","turn":"t1","bot":"b1","spec":{"kind":"question","questions":[{"id":"q1","question":"Code?","secret":true}]},"state":"pending","createdAt":1}}""")
        store.keepDraft("c1", "123456")
        assertNull(store.now.drafts["c1"])
        store.addToDraft("c1", "not sent")
        assertEquals("not sent", store.now.drafts["c1"], "a message that could not be sent still comes back")
    }

    // What the phone keeps.

    @Test fun aSnapshotBringsBackTheChatsAndGoesOnFromItsRev() {
        val store = store()
        store.hear(hello(2))
        assertNull(store.snapshot(null, emptyList()), "nothing to keep before the feed caught up")
        store.hear(message("m1", "bot", 10, rev = 1))
        store.hear(message("m2", "bot", 20, rev = 2))
        val kept = StoreSnapshot.read(store.snapshot(Person("p", "Ada"), emptyList())!!.write())!!
        val again = ChatStore { 50 }
        again.restore(kept)
        again.select("c1")
        assertTrue(again.now.caughtUp)
        assertEquals(2, again.now.lastRev)
        assertEquals(listOf("m1", "m2"), again.now.messages.map { it.id })
        assertEquals("m2", again.now.latest["c1"]?.id)
        again.hear("""{"type":"messages.deleted","rev":3,"chat":"c1","ids":["m1"]}""")
        assertEquals(listOf("m2"), again.now.messages.map { it.id })
        assertNull(StoreSnapshot.read(kept.copy(version = 0).write()))
        assertNull(StoreSnapshot.read("{"))
    }

    @Test fun aServerWhoseHistoryEndsBeforeTheKeptRevStartsOver() {
        val store = store()
        store.hear(hello(50))
        store.hear(message("old", "bot", 50))
        store.keepDraft("c1", "kept")
        store.apply(listOf(hello(3), message("new", "bot", 1)).map { Result.success(wire.decodeFromString(it)) })
        assertTrue(store.startOver)
        assertTrue(store.now.messages.isEmpty() && store.now.latest.isEmpty())
        assertNull(store.now.lastRev)
        assertNull(store.snapshot(null, emptyList()))
        assertEquals("kept", store.takeDraft("c1"))
    }

    @Test fun theChatsListedForABotAreItsOwn() {
        val store = store()
        store.setCatalog(
            emptyList(),
            chats = listOf(Chat(id = "own", title = "Own", bot = "b"), Chat(id = "between", title = "Between", bot = "b", fromBot = "a"), Chat(id = "work", title = "Work", bot = "b")),
            routines = listOf(Routine(id = "r", bot = "b", chat = "work", name = "Work", prompt = "", schedule = ScheduleCron("50 7 * * *"), timezone = "UTC", enabled = true, followsWork = true)),
        )
        assertEquals(listOf("own"), store.now.chatsOf("b").map { it.id })
        store.hear(message("m1", "bot", 10, chat = "work"))
        assertEquals(listOf("work", "own"), store.now.chatsOf("b").map { it.id })
    }

    // A sending that failed here may have reached the server all the same; sent again it must not come twice.

    @Test fun theSameMessageSentAgainKeepsItsNonceAndAChangedOneGetsItsOwn() {
        val store = store()
        assertTrue(store.couldNotSend(Unsent("c1", "n1", "merhaba", listOf("f"))))
        assertTrue(store.couldNotSend(Unsent("c1", "n2", "evet", replyTo = "b1")))
        assertEquals("n1", store.nonceOfUnsent("c1", "merhaba", listOf("f"), null))
        assertEquals("n2", store.nonceOfUnsent("c1", "evet", emptyList(), "b1"))
        assertNull(store.nonceOfUnsent("c1", "merhaba!", listOf("f"), null))
        assertNull(store.nonceOfUnsent("c1", "merhaba", emptyList(), null))
        assertNull(store.nonceOfUnsent("c2", "merhaba", listOf("f"), null))
        assertNull(store.nonceOfUnsent("c1", "merhaba", listOf("f"), "b1"))
    }

    @Test fun oneThatHadArrivedIsNotPutBack() {
        val store = store()
        store.hear(message("m1", "p1", 7, nonce = "n1"))
        assertFalse(store.couldNotSend(Unsent("c1", "n1", "merhaba")))
        assertNull(store.nonceOfUnsent("c1", "merhaba", emptyList(), null))
    }

    @Test fun oneThatArrivesLateIsTakenOutOfTheDraftUnlessItWasChanged() {
        for ((kept, left) in listOf(
            "merhaba" to "", "merhaba, nasılsın" to "merhaba, nasılsın", "merhaba\n\nbir de şunu" to "bir de şunu",
            "önce\n\nmerhaba" to "önce", "önce\n\nmerhaba\n\nsonra" to "önce\n\nsonra",
        )) {
            val store = store()
            store.couldNotSend(Unsent("c2", "n1", "merhaba"))
            store.addToDraft("c2", kept)
            store.hear(message("m1", "p1", 7, chat = "c2", nonce = "n1"))
            assertEquals("n1", store.now.arrivedLate?.nonce)
            assertEquals(left, store.takeDraft("c2"))
        }
    }

    // What is new to the person.

    private val now = 1_000_000L

    private var clock = 0L

    /** A store of the person `me` that started ten minutes ago. */
    private fun early(): ChatStore {
        clock = now - 600_000
        val store = ChatStore { clock }
        clock = now
        store.setMe("me")
        return store
    }

    @Test fun aChatOpensOnTheFirstMessageWrittenSinceItWasRead() {
        val store = early()
        store.hear(message("old", "bot", now - 900_000))
        store.hear(message("a", "bot", now - 60_000))
        store.hear(message("b", "bot", now - 30_000))
        assertNull(store.now.firstNew, "no chat is open")
        store.select("c1")
        assertEquals(FirstNew("a", false), store.now.firstNew)
        store.select("c1")
        assertEquals("a", store.now.firstNew?.id, "the same visit")
        store.hide("c1")
        assertNull(store.now.firstNew)
        store.select("c1")
        assertNull(store.now.firstNew, "read the time before")
    }

    @Test fun thePersonsOwnWordsFromAnotherDeviceEndWhatIsNew() {
        val store = early()
        store.hear(message("a", "bot", now - 60_000))
        store.hear(message("mine", "me", now - 50_000))
        store.select("c1")
        assertNull(store.now.firstNew)
        store.select("c2")
        store.hear(message("x", "bot", now - 40_000, chat = "c2"))
        assertEquals(FirstNew("x", true), store.now.firstNew)
        store.hear(message("live", "bot", now + 60_000, chat = "c2"))
        assertEquals("x", store.now.firstNew?.id)
    }

    @Test fun comingBackToTheAppMovesTheLineOnlyWhenSomethingCame() {
        val store = early()
        store.hear(message("a", "bot", now - 60_000))
        store.select("c1")
        store.away()
        store.back()
        assertEquals("a", store.now.firstNew?.id, "nothing came: the line stays")
        clock = now + 1000
        store.away()
        clock = now + 30_000
        store.back()
        store.hear(message("b", "bot", now + 20_000))
        assertEquals("b", store.now.firstNew?.id)
    }

    @Test fun aChatReadOnAnotherDeviceIsNotNewHere() {
        fun read(at: Long) = """{"type":"chats.read","person":"me","reads":[{"chat":"c1","at":$at}]}"""
        val store = early()
        store.hear(message("a", "bot", now - 60_000))
        store.hear(message("b", "bot", now - 30_000))
        store.hear(message("x", "bot", now - 30_000, chat = "c2"))
        store.hear(read(now - 60_000))
        assertEquals(setOf("c1", "c2"), store.now.unread, "read only up to the first of the two")
        store.hear(read(now - 30_000))
        assertEquals(setOf("c2"), store.now.unread)
        store.hear(message("c", "bot", now - 10_000))
        store.select("c1")
        assertEquals("c", store.now.firstNew?.id)
        assertEquals(ReadPoint("c1", now - 10_000), store.now.onScreen)
        store.hide("c1")
        assertNull(store.now.onScreen)
    }
}
