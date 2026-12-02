package dev.droidlab.agent.relay

import java.net.URLDecoder

/** What the computer's QR carries: `droidlab://relay?u=<wss url>&r=<room>&k=<secret>`. */
data class Invite(val url: String, val room: String, val secret: String) {
    /** Where the agent connects. */
    fun endpoint(): String = "$url/v1/room/$room/agent"

    companion object {
        private val ROOM = Regex("^[A-Za-z0-9_-]{16,64}$")

        /** Null unless the text is a well-formed invite for a secure (or loopback test) relay. */
        fun parse(text: String): Invite? {
            val raw = text.trim()
            val prefix = "droidlab://relay?"
            if (!raw.startsWith(prefix)) return null
            val q = raw.removePrefix(prefix).split('&').mapNotNull {
                val i = it.indexOf('=')
                if (i <= 0) null else it.substring(0, i) to URLDecoder.decode(it.substring(i + 1), "UTF-8")
            }.toMap()
            val url = q["u"]?.trimEnd('/') ?: return null
            val room = q["r"] ?: return null
            val secret = q["k"] ?: return null
            if (!ROOM.matches(room) || secret.isEmpty() || secret.length > 128) return null
            val secure = url.startsWith("wss://")
            val loopback = url.startsWith("ws://127.0.0.1") || url.startsWith("ws://localhost")
            if (!secure && !loopback) return null
            return Invite(url, room, secret)
        }
    }
}
