package com.openrustbot.kit

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNull

class ServersTest {
    @Test fun theLinkInTheQrCodeReads() {
        assertEquals(
            PairCode(url = "https://bots.example.com:8443", server = "srv-1", code = "Zm9v-YmFy_9"),
            pairCode("openrustbot://pair?url=https%3A%2F%2Fbots.example.com%3A8443&code=Zm9v-YmFy_9&server=srv-1"),
        )
        assertEquals("http://192.168.1.5:7420", pairCode("openrustbot://pair?url=http%3A%2F%2F192.168.1.5%3A7420&code=abc")?.url)
    }

    @Test fun otherLinksAreNotPairCodes() {
        for (link in listOf(
            "https://bots.example.com/pair?url=x&code=y", "openrustbot://pair?url=https%3A%2F%2Fbots.example.com",
            "openrustbot://pair?url=file%3A%2F%2F%2Fetc&code=y", "other://pair?url=https%3A%2F%2Fbots.example.com&code=y", "not a link",
        )) assertNull(pairCode(link), link)
    }

    @Test fun aChatsLinkNamesOnePlainChat() {
        assertEquals("c-12", chatOfLink("openrustbot://chat/c-12"))
        for (link in listOf("openrustbot://pair?url=x", "openrustbot://thread/c-12", "openrustbot://chat/a/b", "openrustbot://chat/..%2Fx", "other://chat/c-12")) {
            assertNull(chatOfLink(link), link)
        }
    }

    private fun server(url: String, token: String) = SavedServer(Credentials(url, token))

    @Test fun theSameServerAddedAgainKeepsItsPlaceAndItsNotices() {
        val first = server("https://home.example/", "a")
        var list = ServerList().adding(first).changing(first.id) { it.copy(pushDevice = "p1") }
        list = list.adding(server("https://office.example", "o")).adding(server("HTTPS://home.example", "b"))
        assertEquals(2, list.servers.size)
        assertEquals(first.id, list.current?.id)
        assertEquals("b", list.current?.credentials?.token)
        assertEquals("p1", list.current?.pushDevice)
    }

    @Test fun removingTheOpenServerOpensAnother() {
        val a = server("https://a.example", "a")
        val b = server("https://b.example", "b")
        val left = ServerList().adding(a).adding(b).removing(b.id)
        assertEquals(a.id, left.current?.id)
        assertNull(left.removing(a.id).current)
    }

    @Test fun twoServersOnOneMachineAreToldApartByTheirPort() {
        assertEquals("127.0.0.1:7498", server("http://127.0.0.1:7498", "a").place)
        assertEquals("home.example", server("https://home.example/", "c").place)
    }

    @Test fun anAddressMayBeWrittenWithoutItsScheme() {
        assertEquals("https://home.example", serverAddress(" home.example "))
        assertEquals("http://10.0.0.2:7420", serverAddress("http://10.0.0.2:7420"))
        assertNull(serverAddress(""))
    }

    @Test fun aKeyIsNotInWhatIsPrinted() {
        val c = Credentials("https://home.example", "hidden")
        assertEquals("Credentials(https://home.example) Endpoint(https://home.example)", "$c ${c.endpoint}")
    }

    /** The server's own test opens this same text (`the_phones_vector_opens`), so both sides keep to one format. */
    private val sealed = "Ac9NiNhb7Y87zku1TmaG2L-EzUM73KmvFCyUVxtmxg4i-JiQ2Dqhmkjh7WVVLMTFp1hDW2lbTVhKIP3ltJLnGe0hWtiOf14YnLkFAx8ljy527HnMTPSH"

    @Test fun aNoticeSealedByTheServerOpensWithThePhonesKey() {
        assertEquals(OpenedNotice("Ada", "Bitti: 3 dosya güncellendi", "chat-1"), NoticeSeal.open(sealed, ByteArray(32) { 7 }))
        assertNull(NoticeSeal.open(sealed, ByteArray(32) { 8 }))
        assertNull(NoticeSeal.open("AAAA", ByteArray(32) { 7 }))
        assertNull(NoticeSeal.open(sealed.dropLast(2), ByteArray(32) { 7 }))
        assertEquals("-_8B", NoticeSeal.base64url(byteArrayOf(0xfb.toByte(), 0xff.toByte(), 1)))
    }
}
