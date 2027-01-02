package com.openrustbot.kit

import kotlinx.coroutines.ExperimentalCoroutinesApi
import kotlinx.coroutines.awaitCancellation
import kotlinx.coroutines.channels.Channel
import kotlinx.coroutines.launch
import kotlinx.coroutines.test.StandardTestDispatcher
import kotlinx.coroutines.test.TestScope
import kotlinx.coroutines.test.advanceTimeBy
import kotlinx.coroutines.test.runCurrent
import kotlinx.coroutines.test.runTest
import java.io.IOException
import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertTrue
import kotlin.time.Duration.Companion.milliseconds
import kotlin.time.Duration.Companion.minutes
import kotlin.time.Duration.Companion.seconds

private class FakeSocket(vararg said: String, fails: IOException? = null) : FeedSocket {
    override val words = Channel<String>(Channel.UNLIMITED)
    val sent = mutableListOf<String>()
    var closed = false

    init {
        said.forEach { words.trySend(it) }
        if (fails != null) words.close(fails)
    }

    override fun send(text: String) {
        sent += text
    }

    override fun close() {
        closed = true
        words.close()
    }
}

@OptIn(ExperimentalCoroutinesApi::class)
class FeedTest {
    private val made = mutableListOf<FakeSocket>()
    private val store = ChatStore { 0 }

    private fun TestScope.feed(vararg next: FakeSocket, refused: suspend () -> Boolean = { false }): Feed {
        val left = ArrayDeque(next.toList())
        return Feed(store, decoding = StandardTestDispatcher(testScheduler), refused = refused) { (left.removeFirstOrNull() ?: FakeSocket()).also { made += it } }
    }

    private fun dropped() = FakeSocket(fails = IOException("gone"))

    @Test fun aDroppedConnectionIsOpenedAgainFromTheLastRev() = runTest {
        val first = FakeSocket(hello(1), message("m1", "p1", 1000, rev = 1))
        val feed = feed(first, FakeSocket(hello(1)))
        backgroundScope.launch { feed.run() }
        runCurrent()
        assertTrue(store.state.value.connected)
        assertEquals("""{"type":"subscribe"}""", first.sent.single())
        first.words.close(IOException("gone"))
        runCurrent()
        assertFalse(store.state.value.connected)
        assertEquals("gone", store.state.value.problem)
        advanceTimeBy(1.seconds)
        assertEquals("""{"type":"subscribe","since":1}""", made[1].sent.single())
        assertTrue(store.state.value.connected)
        assertTrue(first.closed)
    }

    @Test fun aConnectionThatNeverOpensIsGivenUp() = runTest {
        val feed = feed(FakeSocket())
        backgroundScope.launch { feed.run() }
        advanceTimeBy(29.seconds)
        assertEquals(1, made.size)
        advanceTimeBy(2.seconds)
        assertEquals(2, made.size)
        assertTrue(made[0].closed)
    }

    @Test fun aQuietConnectionIsKept() = runTest {
        val feed = feed(FakeSocket(hello(1)))
        backgroundScope.launch { feed.run() }
        advanceTimeBy(30.minutes)
        assertEquals(1, made.size)
        assertTrue(store.state.value.connected)
    }

    @Test fun aRefusedKeyEndsTheFeed() = runTest {
        for (socket in listOf(FakeSocket(fails = KeyRefused()), dropped())) {
            made.clear()
            val feed = feed(socket, refused = { true })
            feed.run()
            assertEquals(1, made.size)
        }
    }

    @Test fun theWaitGrowsAndWakingEndsIt() = runTest {
        val feed = feed(*Array(12) { dropped() })
        backgroundScope.launch { feed.run() }
        advanceTimeBy(40.seconds)
        runCurrent()
        val tried = made.size
        assertTrue(tried in 5..8, "$tried tries in 40 s")
        feed.wake()
        runCurrent()
        assertEquals(tried + 1, made.size)
    }

    @Test fun backAfterAWhileTheSocketIsMadeAnewAtOnceWithoutAskingOfTheKey() = runTest {
        var asked = 0
        val feed = feed(FakeSocket(hello(1)), FakeSocket(hello(1)), refused = { asked++; false })
        backgroundScope.launch { feed.run() }
        runCurrent()
        feed.wake(2.seconds)
        runCurrent()
        assertEquals(1, made.size, "a moment away keeps the socket")
        feed.wake(60.seconds)
        runCurrent()
        assertEquals(2, made.size)
        assertTrue(made[0].closed && store.state.value.connected)
        assertEquals(0, asked)
        assertEquals(null, store.state.value.problem)
    }

    @Test fun aQuestionOverADeadNetworkDoesNotHoldTheNextTryUp() = runTest {
        val feed = feed(dropped(), FakeSocket(hello(1)), refused = { awaitCancellation() })
        backgroundScope.launch { feed.run() }
        advanceTimeBy(5.seconds)
        assertTrue(store.state.value.connected)
    }

    @Test fun whatPiledUpIsTakenAtOnceInItsOrder() = runTest {
        store.select("c1")
        val feed = feed(FakeSocket(*Array(200) { message("m$it", "p1", it.toLong()) }))
        val sizes = mutableListOf<Int>()
        backgroundScope.launch { store.state.collect { sizes += it.messages.size } }
        runCurrent()
        backgroundScope.launch { feed.run() }
        advanceTimeBy(1.milliseconds)
        assertEquals((0..199).map { "m$it" }, store.state.value.messages.map { it.id })
        assertEquals(listOf(0, 200), sizes.distinct(), "one look for all of them")
    }

    @Test fun aServerWithAnotherHistoryIsAskedForEverything() = runTest {
        store.hear(hello(9))
        store.hear(message("old", "p1", 9))
        val feed = feed(FakeSocket(hello(2)), FakeSocket(hello(2)))
        backgroundScope.launch { feed.run() }
        runCurrent()
        assertEquals("""{"type":"subscribe","since":9}""", made[0].sent.single())
        assertEquals("""{"type":"subscribe"}""", made[1].sent.single())
    }

    @Test fun endingTheFeedClosesItsSocket() = runTest {
        val feed = feed(FakeSocket(hello(1)))
        val running = launch { feed.run() }
        runCurrent()
        running.cancel()
        runCurrent()
        assertTrue(made.single().closed)
    }
}
