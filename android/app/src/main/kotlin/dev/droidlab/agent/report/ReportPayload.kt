package dev.droidlab.agent.report

import org.json.JSONObject

/** The JSON the relay's POST /v1/report accepts. Pure, so it is unit-tested on the JVM. */
object ReportPayload {
    const val MAX_LOG_CHARS = 120_000

    /** The redacted, size-bounded fields of one report. */
    fun fields(
        kind: String,
        app: String,
        version: String,
        device: String,
        android: String,
        message: String,
        status: String,
        log: String,
    ): Map<String, String> = linkedMapOf(
        "kind" to kind,
        "app" to app,
        "version" to version,
        "device" to device,
        "android" to android,
        "message" to Redactor.redact(message).take(2_000),
        "status" to Redactor.redact(status).take(4_000),
        "log" to Redactor.redact(log).takeLast(MAX_LOG_CHARS),
    )

    fun build(
        kind: String,
        app: String,
        version: String,
        device: String,
        android: String,
        message: String,
        status: String,
        log: String,
    ): JSONObject = JSONObject().also { j ->
        fields(kind, app, version, device, android, message, status, log).forEach { (k, v) -> j.put(k, v) }
    }

    /** Same error text within [windowMs] is reported once, so a reconnect loop does not flood. */
    class Dedupe(private val windowMs: Long = 5 * 60_000L) {
        private val seen = HashMap<String, Long>()

        @Synchronized
        fun shouldSend(key: String, nowMs: Long): Boolean {
            val last = seen[key]
            if (last != null && nowMs - last < windowMs) return false
            seen[key] = nowMs
            if (seen.size > 50) seen.entries.removeIf { nowMs - it.value >= windowMs }
            return true
        }
    }
}
