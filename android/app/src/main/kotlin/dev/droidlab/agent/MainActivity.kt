package dev.droidlab.agent

import android.app.Activity
import android.content.ClipData
import android.content.ClipboardManager
import android.content.Context
import android.content.Intent
import android.database.ContentObserver
import android.graphics.Typeface
import android.net.ConnectivityManager
import android.net.NetworkCapabilities
import android.net.wifi.WifiManager
import android.os.Build
import android.os.Bundle
import android.os.Handler
import android.os.Looper
import android.provider.Settings
import android.view.ViewGroup
import android.widget.Button
import android.widget.LinearLayout
import android.widget.ScrollView
import android.widget.TextView
import android.widget.Toast
import com.google.zxing.integration.android.IntentIntegrator
import dev.droidlab.agent.relay.Invite
import dev.droidlab.agent.report.Reporter
import dev.droidlab.agent.relay.RelayService
import dev.droidlab.agent.relay.RelayStatus
import dev.droidlab.agent.update.ReleaseParser
import dev.droidlab.agent.update.Updater

/** One screen: readiness checklist, the command to run on the computer, and shortcuts. */
class MainActivity : Activity() {
    private lateinit var discovery: AdbServiceDiscovery
    private lateinit var checklist: TextView
    private lateinit var next: TextView
    private lateinit var command: TextView
    private lateinit var remote: TextView
    private var connectEndpoint: String? = null
    private var pairingEndpoint: String? = null

    override fun onCreate(savedInstanceState: Bundle?) {
        super.onCreate(savedInstanceState)
        setContentView(buildUi())
        discovery = AdbServiceDiscovery(this) { connect, pairing ->
            connectEndpoint = connect
            pairingEndpoint = pairing
            render()
        }
    }

    // Re-render when the user flips Developer options / Wireless debugging while this screen is up.
    private val settingsObserver = object : ContentObserver(Handler(Looper.getMainLooper())) {
        override fun onChange(selfChange: Boolean) = render()
    }

    override fun onStart() {
        super.onStart()
        RelayService.listener = { runOnUiThread { renderRemote(it) } }
        renderRemote(RelayService.status)
        discovery.start()
        contentResolver.registerContentObserver(Settings.Global.CONTENT_URI, true, settingsObserver)
        render()
    }

    override fun onResume() {
        super.onResume()
        render() // the user comes back from Settings after toggling something
    }

    override fun onStop() {
        RelayService.listener = null
        contentResolver.unregisterContentObserver(settingsObserver)
        discovery.stop()
        super.onStop()
    }

    private fun snapshot(): Snapshot = Snapshot(
        sdkInt = Build.VERSION.SDK_INT,
        developerOptionsOn = global("development_settings_enabled"),
        wirelessDebuggingOn = global("adb_wifi_enabled"),
        wifiAddress = wifiAddress(),
        connectEndpoint = connectEndpoint,
        pairingEndpoint = pairingEndpoint,
    )

    private fun global(key: String): Boolean =
        runCatching { Settings.Global.getInt(contentResolver, key, 0) == 1 }.getOrDefault(false)

    @Suppress("DEPRECATION")
    private fun wifiAddress(): String? = runCatching { wifiAddressUnsafe() }.getOrNull()

    @Suppress("DEPRECATION")
    private fun wifiAddressUnsafe(): String? {
        val cm = getSystemService(Context.CONNECTIVITY_SERVICE) as ConnectivityManager
        val net = cm.activeNetwork ?: return null
        val caps = cm.getNetworkCapabilities(net) ?: return null
        if (!caps.hasTransport(NetworkCapabilities.TRANSPORT_WIFI)) return null
        val ip = (applicationContext.getSystemService(Context.WIFI_SERVICE) as WifiManager)
            .connectionInfo?.ipAddress ?: return null
        if (ip == 0) return null
        return "${ip and 0xff}.${ip shr 8 and 0xff}.${ip shr 16 and 0xff}.${ip shr 24 and 0xff}"
    }

    private fun render() {
        val s = snapshot()
        checklist.text = ReadinessModel.steps(s).joinToString("\n") {
            (if (it.done) "✓  " else "✗  ") + it.title
        } + (s.wifiAddress?.let { "\n\nPhone address: $it" } ?: "")
        next.text = ReadinessModel.nextAction(s)
        val cmd = ReadinessModel.computerCommand(s)
        command.text = cmd ?: "-"
        command.tag = cmd
    }

    private fun buildUi(): ScrollView {
        val pad = (16 * resources.displayMetrics.density).toInt()
        val col = LinearLayout(this).apply {
            orientation = LinearLayout.VERTICAL
            setPadding(pad, pad * 2, pad, pad)
        }
        fun label(size: Float, bold: Boolean = false) = TextView(this).apply {
            textSize = size
            if (bold) setTypeface(typeface, Typeface.BOLD)
            layoutParams = LinearLayout.LayoutParams(
                ViewGroup.LayoutParams.MATCH_PARENT,
                ViewGroup.LayoutParams.WRAP_CONTENT,
            ).apply { bottomMargin = pad / 2 }
        }
        fun button(title: String, onClick: () -> Unit) = Button(this).apply {
            text = title
            isAllCaps = false
            setOnClickListener { onClick() }
        }

        col.addView(label(24f, true).apply { text = "DroidLab" })
        col.addView(label(14f).apply { text = "Use adb from your computer, no cable." })
        checklist = label(16f).apply { setPadding(0, pad, 0, pad) }
        col.addView(checklist)
        next = label(16f, true)
        col.addView(next)
        col.addView(label(13f).apply { text = "Run on the computer:"; setPadding(0, pad, 0, 0) })
        command = label(15f).apply {
            typeface = Typeface.MONOSPACE
            setTextIsSelectable(true)
        }
        col.addView(command)
        col.addView(button("Copy command") {
            (command.tag as? String)?.let {
                (getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager)
                    .setPrimaryClip(ClipData.newPlainText("adb", it))
                Toast.makeText(this, "Copied", Toast.LENGTH_SHORT).show()
            }
        })
        col.addView(button("Get 6-digit pairing code") { openPairingCode() })
        col.addView(button("Open Developer options") {
            open(Settings.ACTION_APPLICATION_DEVELOPMENT_SETTINGS, "Turn on Developer options first")
        })
        col.addView(button("Open Wi-Fi settings") {
            open(Settings.ACTION_WIFI_SETTINGS, "Cannot open Wi-Fi settings")
        })
        col.addView(label(18f, true).apply { text = "Remote access (different Wi-Fi)"; setPadding(0, pad * 2, 0, 0) })
        col.addView(label(12f).apply {
            text = "On the computer open DroidLab > Remote and show the QR, then scan it here. " +
                "Your phone still needs to be paired once (below)."
        })
        remote = label(15f, true)
        col.addView(remote)
        col.addView(button("Scan invite QR") {
            IntentIntegrator(this).setPrompt("Scan the QR shown on your computer")
                .setBeepEnabled(false).setOrientationLocked(false).initiateScan()
        })
        col.addView(button("Paste invite link") {
            val clip = (getSystemService(Context.CLIPBOARD_SERVICE) as ClipboardManager)
                .primaryClip?.getItemAt(0)?.text?.toString()
            if (clip == null) Toast.makeText(this, "Clipboard is empty", Toast.LENGTH_SHORT).show() else startRemote(clip)
        })
        col.addView(button("Check for updates") { checkForUpdate() })
        col.addView(button("Stop remote access") { RelayService.stop(this) })
        col.addView(button("Report a problem") { reportProblem() })
        col.addView(label(11f).apply {
            text = "Crashes and remote-access errors are sent automatically to your own server " +
                "(adb.xlabrnd.com) with this app's recent log. The invite secret is removed first."
        })
        col.addView(label(12f).apply {
            text = "First time only: in Wireless debugging choose \"Pair device with QR code\" and scan " +
                "the code shown by droidlab-adb pair-qr, or \"Pair device with pairing code\" and use " +
                "the code shown there."
            setPadding(0, pad, 0, 0)
        })
        return ScrollView(this).apply { addView(col) }
    }

    private fun reportProblem() {
        val status = buildString {
            append(checklist.text).append('\n').append(next.text).append('\n').append(remote.text)
        }
        Toast.makeText(this, "Sending report...", Toast.LENGTH_SHORT).show()
        val reporter = Reporter(this)
        Thread {
            val sent = reporter.send("manual", "Reported by the user from the app", status)
            val msg = sent.fold(
                { "Report sent (id $it)" },
                {
                    reporter.enqueue("manual", "Reported by the user from the app", status)
                    "Could not send now (${it.message}). Saved, will retry next launch."
                },
            )
            runOnUiThread { Toast.makeText(this, msg, Toast.LENGTH_LONG).show() }
        }.start()
    }

    private fun checkForUpdate() {
        val updater = Updater(this)
        Toast.makeText(this, "Checking for updates...", Toast.LENGTH_SHORT).show()
        Thread {
            val msg = runCatching {
                val latest = updater.latest()
                when {
                    latest == null -> "Could not check for updates."
                    !ReleaseParser.isNewer(updater.installedVersion(), latest.tag) ->
                        "You have the latest version (${updater.installedVersion()})."
                    !updater.canInstall() -> {
                        runOnUiThread { updater.openInstallPermissionSettings() }
                        "Allow installs from DroidLab, then tap Check for updates again."
                    }
                    else -> updater.downloadAndInstall(latest)
                        .fold({ "Update ${latest.tag} downloaded, confirm to install." }, { "Update failed: ${it.message}" })
                }
            }.getOrElse { "Update check failed: ${it.message}" }
            runOnUiThread { Toast.makeText(this, msg, Toast.LENGTH_LONG).show() }
        }.start()
    }

    private fun renderRemote(st: RelayStatus) {
        remote.text = when {
            st.error != null -> "Not connected: ${st.error}"
            !st.relayUp -> "Remote access is off."
            st.controllerUp -> "Connected. Your computer is attached."
            else -> "Waiting for your computer to connect..."
        }
    }

    @Deprecated("ZXing's scanner reports through the classic result callback")
    override fun onActivityResult(requestCode: Int, resultCode: Int, data: Intent?) {
        val scan = IntentIntegrator.parseActivityResult(requestCode, resultCode, data)
        if (scan?.contents == null) return super.onActivityResult(requestCode, resultCode, data)
        startRemote(scan.contents)
    }

    private fun startRemote(text: String) {
        if (Invite.parse(text) == null) {
            Toast.makeText(this, "That is not a DroidLab invite (needs a wss:// relay).", Toast.LENGTH_LONG).show()
            return
        }
        if (Build.VERSION.SDK_INT >= 33) {
            requestPermissions(arrayOf(android.Manifest.permission.POST_NOTIFICATIONS), 7) // optional
        }
        RelayService.start(this, text)
    }

    /**
     * Takes the user to Wireless debugging, where "Pair device with pairing code" shows the
     * 6 digits to type on the computer. Falls back to Developer options if this phone's Settings
     * does not expose the page (Android 10 and older have no such page at all).
     */
    private fun openPairingCode() {
        val direct = Intent().setClassName(
            "com.android.settings",
            "com.android.settings.Settings\$WirelessDebuggingActivity",
        ).addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)
        val opened = Build.VERSION.SDK_INT >= 30 && runCatching { startActivity(direct) }.isSuccess
        if (opened) {
            Toast.makeText(this, "Tap \"Pair device with pairing code\" and type the 6 digits on the computer", Toast.LENGTH_LONG).show()
        } else {
            Toast.makeText(
                this,
                "Open Wireless debugging > Pair device with pairing code (Android 11 or newer)",
                Toast.LENGTH_LONG,
            ).show()
            open(Settings.ACTION_APPLICATION_DEVELOPMENT_SETTINGS, "Turn on Developer options first")
        }
    }

    private fun open(action: String, failure: String) {
        runCatching { startActivity(Intent(action)) }
            .onFailure { Toast.makeText(this, failure, Toast.LENGTH_LONG).show() }
    }
}
