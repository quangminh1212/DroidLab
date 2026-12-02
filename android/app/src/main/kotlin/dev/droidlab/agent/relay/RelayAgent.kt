package dev.droidlab.agent.relay

import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.Response
import okhttp3.WebSocket
import okhttp3.WebSocketListener
import okio.ByteString
import okio.ByteString.Companion.toByteString
import org.json.JSONArray
import org.json.JSONObject
import java.net.InetSocketAddress
import java.net.Socket
import java.util.concurrent.ConcurrentHashMap
import java.util.concurrent.Executors
import java.util.concurrent.LinkedBlockingQueue
import java.util.concurrent.Semaphore
import java.util.concurrent.TimeUnit
import java.util.concurrent.atomic.AtomicReference

/** A Wireless-debugging endpoint this phone itself advertises over mDNS. */
data class Advertised(val kind: String, val name: String, val host: String, val port: Int)

/** What the UI shows. */
data class RelayStatus(
    val relayUp: Boolean = false,
    val controllerUp: Boolean = false,
    val error: String? = null,
)

/**
 * The phone end of a DLRELAY/1 room. It dials out (so no inbound port and no shared Wi-Fi is
 * needed), and opens TCP connections only to ports the phone advertised for itself over mDNS, so
 * a compromised relay or controller cannot turn the phone into a general proxy.
 */
class RelayAgent(
    private val invite: Invite,
    private val onStatus: (RelayStatus) -> Unit,
) {
    private val http = OkHttpClient.Builder().pingInterval(25, TimeUnit.SECONDS).build()
    private val pool = Executors.newCachedThreadPool()
    private val streams = ConcurrentHashMap<Int, Stream>()
    private val advertised = AtomicReference<List<Advertised>>(emptyList())

    @Volatile private var socket: WebSocket? = null

    @Volatile private var stopped = false

    @Volatile private var attempt = 0

    @Volatile private var status = RelayStatus()

    fun start() = connect()

    fun stop() {
        stopped = true
        socket?.close(1000, "stop")
        closeAll()
        pool.shutdownNow()
        http.dispatcher.executorService.shutdown()
    }

    /** Called whenever mDNS discovery changes. */
    fun setAdvertised(list: List<Advertised>) {
        advertised.set(list)
        sendServices()
    }

    private fun publish(s: RelayStatus) {
        status = s
        onStatus(s)
    }

    private fun connect() {
        if (stopped) return
        socket = http.newWebSocket(Request.Builder().url(invite.endpoint()).build(), Listener())
    }

    private fun scheduleReconnect() {
        if (stopped) return
        val delay = minOf(15_000L, 1_000L shl minOf(attempt, 4))
        attempt++
        runCatching {
            pool.execute {
                runCatching { Thread.sleep(delay) }
                connect()
            }
        }
    }

    private fun sendServices() {
        val ws = socket ?: return
        if (!status.relayUp) return
        val arr = JSONArray()
        advertised.get().forEach {
            arr.put(JSONObject().put("name", it.name).put("kind", it.kind).put("port", it.port))
        }
        ws.send(JSONObject().put("t", "services").put("services", arr).toString())
    }

    private fun closeAll() {
        val all = streams.values.toList()
        streams.clear()
        all.forEach { it.close(notify = false) }
    }

    private fun sendFrame(f: Frame): Boolean = socket?.send(Mux.encode(f).toByteString()) ?: false

    private inner class Listener : WebSocketListener() {
        override fun onOpen(webSocket: WebSocket, response: Response) {
            webSocket.send(JSONObject().put("t", "hello").put("secret", invite.secret).toString())
        }

        override fun onMessage(webSocket: WebSocket, text: String) {
            if (webSocket !== socket) return
            val v = runCatching { JSONObject(text) }.getOrNull() ?: return
            when (v.optString("t")) {
                "ready" -> {
                    attempt = 0
                    publish(RelayStatus(relayUp = true, controllerUp = v.optBoolean("peer")))
                    sendServices()
                }
                "peer" -> {
                    val up = v.optBoolean("up")
                    if (!up) closeAll()
                    publish(status.copy(controllerUp = up))
                }
            }
        }

        override fun onMessage(webSocket: WebSocket, bytes: ByteString) {
            if (webSocket !== socket) return
            when (val f = Mux.decode(bytes.toByteArray()) ?: return) {
                is Frame.Open -> pool.execute { open(f) }
                is Frame.Data -> streams[f.stream]?.incoming(f.data)
                is Frame.Window -> streams[f.stream]?.credit
                    ?.release(f.credit.coerceAtMost(Int.MAX_VALUE.toLong()).toInt())
                is Frame.Close -> streams.remove(f.stream)?.close(notify = false)
                else -> {}
            }
        }

        override fun onClosed(webSocket: WebSocket, code: Int, reason: String) =
            down(webSocket, code, reason)

        override fun onFailure(webSocket: WebSocket, t: Throwable, response: Response?) =
            down(webSocket, null, t.message ?: "connection failed")

        private fun down(webSocket: WebSocket, code: Int?, reason: String) {
            if (webSocket !== socket) return // a replaced connection reporting late
            closeAll()
            // 4003: the secret does not match this room; 4001: bad hello. Retrying cannot help.
            val fatal = code == 4003 || code == 4001
            publish(
                RelayStatus(
                    error = if (fatal) "Relay rejected this invite ($code)" else reason.ifBlank { null },
                ),
            )
            if (fatal) stopped = true else scheduleReconnect()
        }
    }

    private fun open(f: Frame.Open) {
        // Only ports this phone advertised itself; the host comes from our own mDNS data.
        val target = advertised.get().firstOrNull { it.port == f.port }
        if (target == null) {
            sendFrame(Frame.OpenFail(f.stream, "port not allowed"))
            return
        }
        val tcp = Socket()
        try {
            tcp.tcpNoDelay = true
            tcp.connect(InetSocketAddress(target.host, target.port), 5_000)
        } catch (e: Exception) {
            runCatching { tcp.close() }
            sendFrame(Frame.OpenFail(f.stream, e.message ?: "connect failed"))
            return
        }
        val s = Stream(f.stream, tcp)
        streams[f.stream] = s
        sendFrame(Frame.OpenOk(f.stream))
        s.run()
    }

    private inner class Stream(val id: Int, val tcp: Socket) {
        val credit = Semaphore(Mux.INITIAL_WINDOW)
        private val queue = LinkedBlockingQueue<ByteArray>()

        @Volatile private var closed = false

        fun incoming(data: ByteArray) {
            if (!closed) queue.put(data)
        }

        /** The socket reader runs on the calling thread; a second thread drains `queue` into it. */
        fun run() {
            runCatching {
                pool.execute {
                    try {
                        val out = tcp.getOutputStream()
                        while (!closed) {
                            val d = queue.poll(500, TimeUnit.MILLISECONDS) ?: continue
                            out.write(d)
                            sendFrame(Frame.Window(id, d.size.toLong()))
                        }
                    } catch (_: Exception) {
                        close(notify = true)
                    }
                }
            }
            try {
                val input = tcp.getInputStream()
                val buf = ByteArray(Mux.MAX_PAYLOAD)
                while (!closed) {
                    val n = input.read(buf)
                    if (n <= 0) break
                    credit.acquire(n) // wait for the controller to have room
                    if (!sendFrame(Frame.Data(id, buf.copyOf(n)))) break
                }
            } catch (_: Exception) {
                // socket closed under us, or interrupted at shutdown
            }
            close(notify = true)
        }

        fun close(notify: Boolean) {
            if (closed) return
            closed = true
            runCatching { tcp.close() }
            if (streams.remove(id, this) && notify) sendFrame(Frame.Close(id))
        }
    }
}
