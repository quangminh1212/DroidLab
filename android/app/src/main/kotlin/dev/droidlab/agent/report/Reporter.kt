package dev.droidlab.agent.report

import android.content.Context
import android.os.Build
import okhttp3.MediaType.Companion.toMediaType
import okhttp3.OkHttpClient
import okhttp3.Request
import okhttp3.RequestBody.Companion.toRequestBody
import org.json.JSONObject
import java.io.File
import java.util.concurrent.TimeUnit

/**
 * Sends problem reports to the owner's own relay (`adb.xlabrnd.com`). A report that cannot be sent
 * (no network) is kept in a small on-disk queue and retried at the next launch.
 */
class Reporter(context: Context) {
    private val app = context.applicationContext
    private val dir = File(app.filesDir, "reports").apply { mkdirs() }

    private val http = OkHttpClient.Builder()
        .connectTimeout(8, TimeUnit.SECONDS)
        .readTimeout(10, TimeUnit.SECONDS)
        .writeTimeout(10, TimeUnit.SECONDS)
        .build()

    private fun payload(kind: String, message: String, status: String, log: String): JSONObject {
        val version = runCatching {
            app.packageManager.getPackageInfo(app.packageName, 0).versionName
        }.getOrNull() ?: "?"
        return ReportPayload.build(
            kind = kind,
            app = app.packageName,
            version = version,
            device = "${Build.MANUFACTURER} ${Build.MODEL}",
            android = "${Build.VERSION.RELEASE} (API ${Build.VERSION.SDK_INT})",
            message = message,
            status = status,
            log = log,
        )
    }

    /** Last lines of this app's own logcat. An app can read only its own log buffer. */
    private fun logTail(): String = runCatching {
        val p = ProcessBuilder("logcat", "-d", "-t", "1500", "-v", "threadtime")
            .redirectErrorStream(true)
            .start()
        val text = p.inputStream.bufferedReader().use { it.readText() }
        p.destroy()
        text
    }.getOrDefault("(logcat unavailable)")

    /** Posts now, on the calling thread (call from a background thread). Returns the report id. */
    fun send(kind: String, message: String, status: String): Result<String> =
        runCatching { payload(kind, message, status, logTail()) }.mapCatching { post(it).getOrThrow() }

    /** Writes a crash to disk synchronously (the process is about to die, so no network here). */
    fun saveCrash(error: Throwable) {
        runCatching {
            val body = payload(
                "crash",
                "${error::class.java.name}: ${error.message}",
                "uncaught exception",
                error.stackTraceToString() + "\n\n" + logTail(),
            )
            File(dir, "crash-${System.currentTimeMillis()}.json").writeText(body.toString())
            trim()
        }
    }

    /** Sends whatever is waiting in the queue (crashes from the last run, failed uploads). */
    fun flushQueue() {
        val files = dir.listFiles { f -> f.name.endsWith(".json") }?.sortedBy { it.name } ?: return
        for (f in files) {
            val ok = runCatching { post(JSONObject(f.readText())).isSuccess }.getOrDefault(false)
            if (ok) f.delete() else break // offline: try again next launch
        }
    }

    /** Keeps a report that could not be sent for the next launch. */
    fun enqueue(kind: String, message: String, status: String) {
        runCatching {
            File(dir, "queued-${System.currentTimeMillis()}.json")
                .writeText(payload(kind, message, status, logTail()).toString())
            trim()
        }
    }

    private fun trim() {
        val all = dir.listFiles()?.sortedBy { it.name } ?: return
        all.dropLast(10).forEach { it.delete() }
    }

    private fun post(body: JSONObject): Result<String> = runCatching {
        val req = Request.Builder()
            .url(ENDPOINT)
            .post(body.toString().toRequestBody("application/json".toMediaType()))
            .build()
        http.newCall(req).execute().use { r ->
            val text = r.body?.string().orEmpty()
            if (!r.isSuccessful) error("server said ${r.code}")
            JSONObject(text).optString("id", "sent")
        }
    }

    companion object {
        const val ENDPOINT = "https://adb.xlabrnd.com/v1/report"
    }
}
