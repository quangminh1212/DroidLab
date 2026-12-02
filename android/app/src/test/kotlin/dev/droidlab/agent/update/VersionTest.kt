package dev.droidlab.agent.update

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNull
import kotlin.test.assertTrue

class VersionTest {
    @Test fun newerOnlyWhenActuallyNewer() {
        assertTrue(ReleaseParser.isNewer("0.1.0", "v0.1.1-alpha"))
        assertTrue(ReleaseParser.isNewer("0.1.0", "v0.2.0"))
        assertFalse(ReleaseParser.isNewer("0.1.0", "v0.1.0-alpha"))
        assertFalse(ReleaseParser.isNewer("0.1.0", "v0.1.0"))
        assertTrue(ReleaseParser.isNewer("0.1.0-alpha", "v0.1.0"))
        assertFalse(ReleaseParser.isNewer("0.2.0", "v0.1.9"))
        assertFalse(ReleaseParser.isNewer("0.1.0", "latest"))
    }

    @Test fun pickRequiresHttpsAndAValidDigest() {
        val digest = "a".repeat(64)
        val good = mapOf("name" to "x.apk", "browser_download_url" to "https://h/x.apk", "digest" to "sha256:$digest")
        assertEquals("https://h/x.apk", ReleaseParser.pick("v1.0.0", listOf(good))?.apkUrl)
        assertNull(ReleaseParser.pick("v1.0.0", listOf(good + ("digest" to null))))
        assertNull(ReleaseParser.pick("v1.0.0", listOf(good + ("browser_download_url" to "http://h/x.apk"))))
        assertNull(ReleaseParser.pick("v1.0.0", listOf(good + ("digest" to "sha256:zz"))))
        assertNull(ReleaseParser.pick("v1.0.0", listOf(mapOf("name" to "notes.txt"))))
    }
}
