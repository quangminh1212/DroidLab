package dev.droidlab.agent.report

/**
 * Removes the pairing secret and room id from text before it leaves the phone. The invite link is
 * a password (it lets anyone join the relay room), so it must never appear in a report or log.
 */
object Redactor {
    private val invite = Regex("droidlab://relay\\?\\S+")
    private val secretField = Regex("(?i)([\"']?secret[\"']?\\s*[:=]\\s*[\"']?)[^\"'\\s,&}]+")
    private val keyParam = Regex("(?i)(\\bk=)[^&\\s\"']+")
    private val roomPath = Regex("/v1/room/[A-Za-z0-9_-]{16,64}/")
    private val roomParam = Regex("(?i)([?&]r=)[A-Za-z0-9_-]{16,64}")

    fun redact(text: String): String = text
        .replace(invite, "droidlab://relay?<redacted>")
        .replace(secretField, "$1<redacted>")
        .replace(keyParam, "$1<redacted>")
        .replace(roomParam, "$1<redacted>")
        .replace(roomPath, "/v1/room/<room>/")
}
