package com.openrustbot.kit

import okhttp3.HttpUrl.Companion.toHttpUrlOrNull
import java.net.InetAddress

/**
 * Whether the server at `url` is on the phone's own network, which the system lets an app reach only once the person
 * allows it. Looks the name up, so it is not for the screen's thread. Tailscale's addresses are a VPN's, which need no
 * such leave.
 */
fun onThisNetwork(url: String, lookUp: (String) -> List<InetAddress> = { InetAddress.getAllByName(it).toList() }): Boolean {
    val host = url.toHttpUrlOrNull()?.host ?: return false
    if (host == "localhost") return false
    // Without the leave such a name is not even looked up.
    if (host.endsWith(".local") || ('.' !in host && ':' !in host)) return true
    return runCatching { lookUp(host) }.getOrDefault(emptyList()).any { it.isSiteLocalAddress || it.isLinkLocalAddress || it.isUniqueLocal }
}

private val InetAddress.isUniqueLocal get() = address.size == 16 && address[0].toInt() and 0xfe == 0xfc
