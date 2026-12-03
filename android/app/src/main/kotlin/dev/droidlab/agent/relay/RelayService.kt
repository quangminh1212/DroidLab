package dev.droidlab.agent.relay

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.Build
import android.os.IBinder
import dev.droidlab.agent.AdbServiceDiscovery
import dev.droidlab.agent.report.ReportPayload
import dev.droidlab.agent.report.Reporter

/**
 * Keeps the relay connection alive while the app is in the background. Android would otherwise
 * kill the socket within minutes, which is exactly when the computer is trying to use it.
 */
class RelayService : Service() {
    private var agent: RelayAgent? = null
    private var discovery: AdbServiceDiscovery? = null
    private var prober: Thread? = null
    @Volatile private var mdns: List<Advertised> = emptyList()
    @Volatile private var legacyUp = false

    override fun onBind(intent: Intent?): IBinder? = null

    override fun onStartCommand(intent: Intent?, flags: Int, startId: Int): Int {
        // startForegroundService() obliges us to call startForeground() even if we then bail out.
        startForeground()
        val invite = intent?.getStringExtra(EXTRA_INVITE)?.let(Invite::parse)
        if (invite == null) {
            stopSelf()
            return START_NOT_STICKY
        }
        shutdown()
        val appContext = applicationContext
        val a = RelayAgent(invite) { publish(it); reportError(appContext, it) }
        agent = a
        discovery = AdbServiceDiscovery(this, onServices = { mdns = it; a.setAdvertised(merged()) }) { _, _ -> }.also { it.start() }
        a.setAdvertised(merged())
        a.start()
        startProber(a)
        return START_NOT_STICKY // the invite secret is deliberately not persisted
    }

    override fun onDestroy() {
        shutdown()
        publish(RelayStatus())
        super.onDestroy()
    }

    private fun shutdown() {
        prober?.interrupt()
        prober = null
        discovery?.stop()
        agent?.stop()
        discovery = null
        agent = null
    }

    private fun merged(): List<Advertised> = LegacyAdb.merge(mdns, Build.VERSION.SDK_INT, legacyUp)

    /**
     * On Android 10 and older, re-checks every few seconds whether adbd listens on 5555 (the user
     * runs `adb tcpip 5555` once over a cable) and re-advertises when that changes. Nothing is
     * probed on Android 11+, where Wireless debugging is announced over mDNS.
     */
    private fun startProber(a: RelayAgent) {
        if (Build.VERSION.SDK_INT >= LegacyAdb.FIRST_MDNS_SDK) return
        prober = Thread {
            try {
                while (!Thread.currentThread().isInterrupted) {
                    val up = LegacyAdb.probe()
                    if (up != legacyUp) {
                        legacyUp = up
                        a.setAdvertised(merged())
                    }
                    Thread.sleep(3_000)
                }
            } catch (_: InterruptedException) {
                // service stopping
            }
        }.also { it.isDaemon = true; it.start() }
    }

    private fun startForeground() {
        val nm = getSystemService(Context.NOTIFICATION_SERVICE) as NotificationManager
        nm.createNotificationChannel(
            NotificationChannel(CHANNEL, "Remote access", NotificationManager.IMPORTANCE_LOW),
        )
        val n = Notification.Builder(this, CHANNEL)
            .setContentTitle("DroidLab remote access is on")
            .setContentText("Your computer can use adb through your relay.")
            .setSmallIcon(android.R.drawable.stat_sys_data_bluetooth)
            .setOngoing(true)
            .build()
        when {
            Build.VERSION.SDK_INT >= 34 ->
                startForeground(1, n, ServiceInfo.FOREGROUND_SERVICE_TYPE_SPECIAL_USE)
            else -> startForeground(1, n)
        }
    }

    companion object {
        const val EXTRA_INVITE = "invite"
        private const val CHANNEL = "remote"

        /** Latest status, observed by the activity. Main-thread delivery is the listener's job. */
        @Volatile var status: RelayStatus = RelayStatus()
            private set

        @Volatile var listener: ((RelayStatus) -> Unit)? = null

        private val dedupe = ReportPayload.Dedupe()

        private fun publish(s: RelayStatus) {
            status = s
            listener?.invoke(s)
        }

        /** Tells the owner's server about a relay failure, at most once per distinct message per 5 minutes. */
        fun reportError(context: Context, s: RelayStatus) {
            val error = s.error ?: return
            if (!dedupe.shouldSend(error, System.currentTimeMillis())) return
            val reporter = Reporter(context)
            Thread {
                val sent = reporter.send("error", "Remote access failed: $error", "relayUp=${s.relayUp} controllerUp=${s.controllerUp}")
                if (sent.isFailure) reporter.enqueue("error", "Remote access failed: $error", "relayUp=${s.relayUp} (queued: offline)")
            }.apply { isDaemon = true }.start()
        }

        fun start(context: Context, invite: String) {
            context.startForegroundService(
                Intent(context, RelayService::class.java).putExtra(EXTRA_INVITE, invite),
            )
        }

        fun stop(context: Context) {
            context.stopService(Intent(context, RelayService::class.java))
        }
    }
}
