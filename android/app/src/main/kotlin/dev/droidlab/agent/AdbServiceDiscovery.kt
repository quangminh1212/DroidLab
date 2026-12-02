package dev.droidlab.agent

import android.content.Context
import android.net.nsd.NsdManager
import android.net.nsd.NsdServiceInfo
import android.os.Handler
import android.os.Looper

/**
 * Watches mDNS for the phone's own Wireless debugging services, so the app can show the exact
 * `ip:port` the computer has to connect to (the port changes every time the toggle is flipped).
 */
class AdbServiceDiscovery(
    context: Context,
    private val onChange: (connect: String?, pairing: String?) -> Unit,
) {
    private val nsd = context.getSystemService(Context.NSD_SERVICE) as NsdManager
    private val main = Handler(Looper.getMainLooper())
    private val resolved = mutableMapOf<String, String>() // type + service name -> host:port
    private var connect: String? = null
    private var pairing: String? = null
    private val listeners = mutableListOf<NsdManager.DiscoveryListener>()

    fun start() {
        stop()
        watch(CONNECT_TYPE) { connect = it }
        watch(PAIRING_TYPE) { pairing = it }
    }

    fun stop() {
        listeners.forEach { runCatching { nsd.stopServiceDiscovery(it) } }
        listeners.clear()
    }

    private fun publish() = main.post { onChange(connect, pairing) }

    @Suppress("DEPRECATION")
    private fun watch(type: String, set: (String?) -> Unit) {
        val listener = object : NsdManager.DiscoveryListener {
            override fun onDiscoveryStarted(serviceType: String) {}
            override fun onDiscoveryStopped(serviceType: String) {}
            override fun onStartDiscoveryFailed(serviceType: String, errorCode: Int) {}
            override fun onStopDiscoveryFailed(serviceType: String, errorCode: Int) {}

            override fun onServiceFound(info: NsdServiceInfo) {
                nsd.resolveService(info, object : NsdManager.ResolveListener {
                    override fun onResolveFailed(i: NsdServiceInfo, errorCode: Int) {}
                    override fun onServiceResolved(i: NsdServiceInfo) {
                        val host = i.host?.hostAddress ?: return
                        val endpoint = "$host:${i.port}"
                        synchronized(resolved) { resolved[type + i.serviceName] = endpoint }
                        set(endpoint)
                        publish()
                    }
                })
            }

            override fun onServiceLost(info: NsdServiceInfo) {
                val remaining = synchronized(resolved) {
                    resolved.remove(type + info.serviceName)
                    resolved.entries.lastOrNull { it.key.startsWith(type) }?.value
                }
                set(remaining)
                publish()
            }
        }
        listeners += listener
        nsd.discoverServices(type, NsdManager.PROTOCOL_DNS_SD, listener)
    }

    private companion object {
        const val CONNECT_TYPE = "_adb-tls-connect._tcp"
        const val PAIRING_TYPE = "_adb-tls-pairing._tcp"
    }
}
