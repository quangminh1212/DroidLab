package dev.droidlab.agent.relay

import java.net.InetSocketAddress
import java.net.Socket

/**
 * Android 10 and older have no Wireless debugging, so no `_adb-tls-connect` mDNS service ever
 * appears. The only route there is `adb tcpip 5555` run once over a cable, after which adbd listens
 * on 127.0.0.1:5555. This advertises exactly that one port, and only while adbd is really there.
 */
object LegacyAdb {
    const val PORT = 5555
    const val FIRST_MDNS_SDK = 30

    /** Pure: what to add to the mDNS-discovered list. */
    fun extra(sdkInt: Int, listening: Boolean): List<Advertised> =
        if (sdkInt < FIRST_MDNS_SDK && listening) {
            listOf(Advertised("connect", "adb-tcpip", "127.0.0.1", PORT))
        } else {
            emptyList()
        }

    fun merge(discovered: List<Advertised>, sdkInt: Int, listening: Boolean): List<Advertised> =
        discovered + extra(sdkInt, listening)

    /** True when something accepts a TCP connection on 127.0.0.1:5555. */
    fun probe(timeoutMs: Int = 400): Boolean = try {
        Socket().use { it.connect(InetSocketAddress("127.0.0.1", PORT), timeoutMs) }
        true
    } catch (_: Exception) {
        false
    }
}
