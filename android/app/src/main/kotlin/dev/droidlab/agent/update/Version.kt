package dev.droidlab.agent.update

/** A release tag such as `v0.2.0` or `v0.1.0-alpha`; ordering ignores the pre-release label. */
data class Version(val major: Int, val minor: Int, val patch: Int, val prerelease: Boolean) :
    Comparable<Version> {
    override fun compareTo(other: Version): Int =
        compareValuesBy(this, other, { it.major }, { it.minor }, { it.patch }, { !it.prerelease })

    companion object {
        private val RE = Regex("""^v?(\d+)\.(\d+)\.(\d+)(-[0-9A-Za-z.-]+)?$""")

        fun parse(text: String): Version? {
            val m = RE.matchEntire(text.trim()) ?: return null
            val (a, b, c) = m.destructured
            return Version(
                a.toIntOrNull() ?: return null,
                b.toIntOrNull() ?: return null,
                c.toIntOrNull() ?: return null,
                m.groupValues[4].isNotEmpty(),
            )
        }
    }
}

/** What the GitHub Releases API told us about one release. */
data class Release(val tag: String, val apkUrl: String, val sha256: String)

object ReleaseParser {
    /**
     * Picks the APK and its checksum out of a `releases/latest`-style JSON object, already decoded
     * to plain maps/lists so this stays unit-testable without Android's org.json.
     * The checksum comes from the asset's `digest` field ("sha256:<hex>").
     */
    fun pick(tag: String, assets: List<Map<String, Any?>>): Release? {
        val apk = assets.firstOrNull { (it["name"] as? String)?.endsWith(".apk") == true } ?: return null
        val url = apk["browser_download_url"] as? String ?: return null
        val digest = (apk["digest"] as? String)?.removePrefix("sha256:")?.lowercase() ?: return null
        if (!url.startsWith("https://") || !Regex("^[0-9a-f]{64}$").matches(digest)) return null
        return Release(tag, url, digest)
    }

    /** True when `candidate` should replace `installed`. Unparseable tags never update. */
    fun isNewer(installed: String, candidate: String): Boolean {
        val a = Version.parse(installed) ?: return false
        val b = Version.parse(candidate) ?: return false
        return b > a
    }
}
