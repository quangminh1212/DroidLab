package dev.droidlab.agent.relay

import android.app.Notification
import android.app.NotificationChannel
import android.app.NotificationManager
import android.app.Service
import android.content.Context
import android.content.Intent
import android.content.pm.ServiceInfo
import android.os.IBinder
import dev.droidlab.agent.AdbServiceDiscovery

/**
 * Keeps the relay connection alive while the app is in the background. Android would otherwise
 * kill the socket within minutes, which is exactly when the computer is trying to use it.
 */
class RelayService : Service() {
    private var agent: RelayAgent? = null
    private var discovery: AdbServiceDiscovery? = null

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
        val a = RelayAgent(invite) { publish(it) }
        agent = a
        discovery = AdbServiceDiscovery(this, onServices = a::setAdvertised) { _, _ -> }.also { it.start() }
        a.start()
        return START_NOT_STICKY // the invite secret is deliberately not persisted
    }

    override fun onDestroy() {
        shutdown()
        publish(RelayStatus())
        super.onDestroy()
    }

    private fun shutdown() {
        discovery?.stop()
        agent?.stop()
        discovery = null
        agent = null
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
        startForeground(1, n, ServiceInfo.FOREGROUND_SERVICE_TYPE_SPECIAL_USE)
    }

    companion object {
        const val EXTRA_INVITE = "invite"
        private const val CHANNEL = "remote"

        /** Latest status, observed by the activity. Main-thread delivery is the listener's job. */
        @Volatile var status: RelayStatus = RelayStatus()
            private set

        @Volatile var listener: ((RelayStatus) -> Unit)? = null

        private fun publish(s: RelayStatus) {
            status = s
            listener?.invoke(s)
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
