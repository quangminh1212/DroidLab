package dev.droidlab.agent.relay

/** DLRELAY/1 stream frames: `[type u8][stream u32 BE][payload]`. Mirrors droidlab-relay (Rust). */
sealed interface Frame {
    val stream: Int

    data class Open(override val stream: Int, val port: Int) : Frame
    data class OpenOk(override val stream: Int) : Frame
    data class OpenFail(override val stream: Int, val reason: String) : Frame
    class Data(override val stream: Int, val data: ByteArray) : Frame
    data class Close(override val stream: Int) : Frame
    data class Window(override val stream: Int, val credit: Long) : Frame
}

object Mux {
    const val MAX_PAYLOAD = 16 * 1024
    const val INITIAL_WINDOW = 256 * 1024

    private const val OPEN = 1
    private const val OPEN_OK = 2
    private const val OPEN_FAIL = 3
    private const val DATA = 4
    private const val CLOSE = 5
    private const val WINDOW = 6

    fun encode(frame: Frame): ByteArray {
        val (kind, payload) = when (frame) {
            is Frame.Open -> OPEN to byteArrayOf((frame.port shr 8).toByte(), frame.port.toByte())
            is Frame.OpenOk -> OPEN_OK to ByteArray(0)
            is Frame.OpenFail -> OPEN_FAIL to frame.reason.toByteArray(Charsets.UTF_8)
            is Frame.Data -> DATA to frame.data
            is Frame.Close -> CLOSE to ByteArray(0)
            is Frame.Window -> WINDOW to u32(frame.credit)
        }
        return byteArrayOf(kind.toByte()) + u32(frame.stream.toLong() and 0xffffffffL) + payload
    }

    /** Returns null for anything that is not a well-formed frame. */
    fun decode(bytes: ByteArray): Frame? {
        if (bytes.size < 5) return null
        val stream = readU32(bytes, 1).toInt()
        val payload = bytes.copyOfRange(5, bytes.size)
        return when (bytes[0].toInt() and 0xff) {
            OPEN -> if (payload.size == 2) {
                Frame.Open(stream, ((payload[0].toInt() and 0xff) shl 8) or (payload[1].toInt() and 0xff))
            } else null
            OPEN_OK -> Frame.OpenOk(stream)
            OPEN_FAIL -> Frame.OpenFail(stream, String(payload, Charsets.UTF_8))
            DATA -> if (payload.size <= MAX_PAYLOAD) Frame.Data(stream, payload) else null
            CLOSE -> Frame.Close(stream)
            WINDOW -> if (payload.size == 4) Frame.Window(stream, readU32(payload, 0)) else null
            else -> null
        }
    }

    private fun u32(v: Long) = byteArrayOf((v shr 24).toByte(), (v shr 16).toByte(), (v shr 8).toByte(), v.toByte())

    private fun readU32(b: ByteArray, at: Int): Long =
        ((b[at].toLong() and 0xff) shl 24) or ((b[at + 1].toLong() and 0xff) shl 16) or
            ((b[at + 2].toLong() and 0xff) shl 8) or (b[at + 3].toLong() and 0xff)
}
