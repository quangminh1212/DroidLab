package dev.droidlab.agent.relay

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertNull
import kotlin.test.assertTrue

class MuxTest {
    private fun hex(b: ByteArray) = b.joinToString("") { "%02x".format(it) }

    @Test fun wireLayoutMatchesRust() {
        assertEquals("01000000019103", hex(Mux.encode(Frame.Open(1, 37123))))
        assertEquals("0400000004000102ff", hex(Mux.encode(Frame.Data(4, byteArrayOf(0, 1, 2, -1)))))
        assertEquals("060000000600010000", hex(Mux.encode(Frame.Window(6, 65536))))
        assertEquals("0500000007", hex(Mux.encode(Frame.Close(7))))
    }

    @Test fun roundTrips() {
        for (f in listOf(Frame.Open(1, 37123), Frame.OpenOk(2), Frame.OpenFail(3, "refused"), Frame.Close(-1), Frame.Window(6, 4_000_000_000L))) {
            assertEquals(f, Mux.decode(Mux.encode(f)))
        }
        val d = Mux.decode(Mux.encode(Frame.Data(4, byteArrayOf(9, 8)))) as Frame.Data
        assertTrue(d.data.contentEquals(byteArrayOf(9, 8)))
    }

    @Test fun malformedIsNullNotACrash() {
        assertNull(Mux.decode(ByteArray(0)))
        assertNull(Mux.decode(byteArrayOf(1, 0, 0, 0, 1, 9)))
        assertNull(Mux.decode(byteArrayOf(99, 0, 0, 0, 1)))
        assertNull(Mux.decode(byteArrayOf(4, 0, 0, 0, 1) + ByteArray(Mux.MAX_PAYLOAD + 1)))
    }

    @Test fun inviteParsing() {
        val room = "A".repeat(22)
        val ok = Invite.parse("droidlab://relay?u=wss%3A%2F%2Frelay.example.com&r=$room&k=sec")
        assertEquals(Invite("wss://relay.example.com", room, "sec"), ok)
        assertEquals("wss://relay.example.com/v1/room/$room/agent", ok?.endpoint())
        assertNull(Invite.parse("droidlab://relay?u=ws%3A%2F%2Fevil.com&r=$room&k=sec"))
        assertNull(Invite.parse("droidlab://relay?u=wss%3A%2F%2Fa.b&r=short&k=sec"))
        assertNull(Invite.parse("https://x"))
        assertTrue(Invite.parse("droidlab://relay?u=ws%3A%2F%2F127.0.0.1%3A8787&r=$room&k=s") != null)
    }
}
