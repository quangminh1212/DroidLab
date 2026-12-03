package dev.droidlab.agent.relay

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertTrue

class LegacyAdbTest {
    private val mdns = Advertised("connect", "adb-xyz", "192.168.1.5", 40123)

    @Test fun androidNineWithAdbdListeningAdvertisesPort5555() {
        val out = LegacyAdb.merge(emptyList(), 28, listening = true)
        assertEquals(listOf(Advertised("connect", "adb-tcpip", "127.0.0.1", 5555)), out)
    }

    @Test fun androidNineWithoutAdbdAdvertisesNothing() {
        assertTrue(LegacyAdb.merge(emptyList(), 28, listening = false).isEmpty())
    }

    @Test fun androidElevenUsesOnlyMdns() {
        assertEquals(listOf(mdns), LegacyAdb.merge(listOf(mdns), 34, listening = true))
    }

    @Test fun onlyLoopbackPort5555IsEverAddedNeverAnotherHost() {
        val extra = LegacyAdb.extra(26, true).single()
        assertEquals("127.0.0.1", extra.host)
        assertEquals(5555, extra.port)
    }
}
