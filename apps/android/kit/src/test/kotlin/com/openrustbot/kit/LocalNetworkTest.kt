package com.openrustbot.kit

import java.net.InetAddress
import java.net.UnknownHostException
import kotlin.test.Test
import kotlin.test.assertEquals

class LocalNetworkTest {
    private fun asks(url: String, vararg at: String) = onThisNetwork(url) { name ->
        // An address is read as it is; a name is given what the test says it stands for.
        if (at.isNotEmpty()) at.map { InetAddress.getByName(it) }
        else if (name.any { it.isLetter() } && ':' !in name) throw UnknownHostException(name)
        else listOf(InetAddress.getByName(name))
    }

    @Test
    fun a_server_at_home_needs_the_persons_leave() {
        for (url in listOf("http://192.168.1.20:7551", "http://10.0.2.2", "http://172.20.0.5:80", "http://[fe80::1]:7551", "http://[fd12::1]", "http://mac.local:7551", "http://nas:7551")) {
            assertEquals(true, asks(url), url)
        }
        assertEquals(true, asks("https://bots.example.com", "192.168.1.20"), "a name that leads home")
    }

    @Test
    fun one_elsewhere_or_on_tailscale_does_not() {
        for (url in listOf("https://203.0.113.9", "http://100.101.102.103:7551", "http://127.0.0.1:7551", "http://localhost:7551", "http://[2001:db8::1]", "not an address")) {
            assertEquals(false, asks(url), url)
        }
        assertEquals(false, asks("https://bots.example.com", "203.0.113.9"))
        assertEquals(false, asks("https://bots.example.com"), "a name that is not found")
    }
}
