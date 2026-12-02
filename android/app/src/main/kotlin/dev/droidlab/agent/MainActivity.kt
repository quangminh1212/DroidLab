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

/** One screen: readiness checklist, the command to run on the computer, and shortcuts. */
class MainActivity : Activity() {
    private lateinit var discovery: AdbServiceDiscovery
    private lateinit var checklist: TextView
    private lateinit var next: TextView
    private lateinit var command: TextView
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
        discovery.start()
        contentResolver.registerContentObserver(Settings.Global.CONTENT_URI, true, settingsObserver)
        render()
    }

    override fun onResume() {
        super.onResume()
        render() // the user comes back from Settings after toggling something
    }

    override fun onStop() {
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
    private fun wifiAddress(): String? {
        val cm = getSystemService(Context.CONNECTIVITY_SERVICE) as ConnectivityManager
        val caps = cm.getNetworkCapabilities(cm.activeNetwork) ?: return null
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
        col.addView(button("Open Developer options") {
            open(Settings.ACTION_APPLICATION_DEVELOPMENT_SETTINGS, "Turn on Developer options first")
        })
        col.addView(button("Open Wi-Fi settings") {
            open(Settings.ACTION_WIFI_SETTINGS, "Cannot open Wi-Fi settings")
        })
        col.addView(label(12f).apply {
            text = "First time only: in Wireless debugging choose \"Pair device with QR code\" and scan " +
                "the code shown by droidlab-adb pair-qr, or \"Pair device with pairing code\" and use " +
                "the code shown there."
            setPadding(0, pad, 0, 0)
        })
        return ScrollView(this).apply { addView(col) }
    }

    private fun open(action: String, failure: String) {
        runCatching { startActivity(Intent(action)) }
            .onFailure { Toast.makeText(this, failure, Toast.LENGTH_LONG).show() }
    }
}
