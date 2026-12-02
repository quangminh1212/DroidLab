package dev.droidlab.agent.update

import android.app.PendingIntent
import android.content.BroadcastReceiver
import android.content.Context
import android.content.Intent
import android.content.IntentFilter
import android.content.pm.PackageInstaller
import android.net.Uri
import android.provider.Settings
import okhttp3.OkHttpClient
import okhttp3.Request
import org.json.JSONObject
import java.security.MessageDigest

/**
 * Self-update from the project's GitHub Releases. The download must match the SHA-256 GitHub
 * reports for the asset, and Android itself refuses an APK not signed by the same key as the
 * installed app, so a swapped download cannot take over the app.
 */
class Updater(private val context: Context, private val repo: String = "quangminh1212/DroidLab") {
    private val http = OkHttpClient()

    /** Blocking; call off the main thread. Returns the newest release or null. */
    fun latest(): Release? {
        val req = Request.Builder()
            .url("https://api.github.com/repos/$repo/releases?per_page=5")
            .header("Accept", "application/vnd.github+json")
            .build()
        http.newCall(req).execute().use { r ->
            if (!r.isSuccessful) return null
            val arr = org.json.JSONArray(r.body?.string() ?: return null)
            // Prereleases are included on purpose: every release so far is an alpha.
            var best: Release? = null
            for (i in 0 until arr.length()) {
                val o = arr.getJSONObject(i)
                if (o.optBoolean("draft")) continue
                val assets = o.getJSONArray("assets").let { a ->
                    (0 until a.length()).map { j -> a.getJSONObject(j).toMap() }
                }
                val rel = ReleaseParser.pick(o.getString("tag_name"), assets) ?: continue
                val b = best
                if (b == null || Version.parse(rel.tag)!! > Version.parse(b.tag)!!) best = rel
            }
            return best
        }
    }

    fun installedVersion(): String =
        context.packageManager.getPackageInfo(context.packageName, 0).versionName ?: "0.0.0"

    fun canInstall(): Boolean = context.packageManager.canRequestPackageInstalls()

    fun openInstallPermissionSettings() {
        context.startActivity(
            Intent(Settings.ACTION_MANAGE_UNKNOWN_APP_SOURCES, Uri.parse("package:${context.packageName}"))
                .addFlags(Intent.FLAG_ACTIVITY_NEW_TASK),
        )
    }

    /** Blocking. Downloads, verifies, then hands the APK to the system installer (user confirms). */
    fun downloadAndInstall(release: Release): Result<Unit> = runCatching {
        val sha = MessageDigest.getInstance("SHA-256")
        val installer = context.packageManager.packageInstaller
        val params = PackageInstaller.SessionParams(PackageInstaller.SessionParams.MODE_FULL_INSTALL)
        val id = installer.createSession(params)
        installer.openSession(id).use { session ->
            http.newCall(Request.Builder().url(release.apkUrl).build()).execute().use { r ->
                check(r.isSuccessful) { "download failed: HTTP ${r.code}" }
                val body = checkNotNull(r.body) { "empty download" }
                session.openWrite("update.apk", 0, body.contentLength()).use { out ->
                    val buf = ByteArray(64 * 1024)
                    body.byteStream().use { input ->
                        while (true) {
                            val n = input.read(buf)
                            if (n < 0) break
                            sha.update(buf, 0, n)
                            out.write(buf, 0, n)
                        }
                    }
                    session.fsync(out)
                }
            }
            val got = sha.digest().joinToString("") { "%02x".format(it) }
            if (got != release.sha256) {
                session.abandon()
                error("checksum mismatch, update rejected")
            }
            val action = "${context.packageName}.UPDATE_RESULT"
            val receiver = object : BroadcastReceiver() {
                override fun onReceive(c: Context, i: Intent) {
                    if (i.getIntExtra(PackageInstaller.EXTRA_STATUS, -1) ==
                        PackageInstaller.STATUS_PENDING_USER_ACTION
                    ) {
                        @Suppress("DEPRECATION")
                        (i.getParcelableExtra<Intent>(Intent.EXTRA_INTENT))
                            ?.addFlags(Intent.FLAG_ACTIVITY_NEW_TASK)?.let(c::startActivity)
                    }
                    runCatching { c.unregisterReceiver(this) }
                }
            }
            if (android.os.Build.VERSION.SDK_INT >= 33) {
                context.registerReceiver(receiver, IntentFilter(action), Context.RECEIVER_NOT_EXPORTED)
            } else {
                @Suppress("UnspecifiedRegisterReceiverFlag")
                context.registerReceiver(receiver, IntentFilter(action))
            }
            val pi = PendingIntent.getBroadcast(
                context, id, Intent(action).setPackage(context.packageName),
                PendingIntent.FLAG_MUTABLE or PendingIntent.FLAG_UPDATE_CURRENT,
            )
            session.commit(pi.intentSender)
        }
    }

    private fun JSONObject.toMap(): Map<String, Any?> =
        keys().asSequence().associateWith { k -> opt(k).takeIf { it != JSONObject.NULL } }
}
