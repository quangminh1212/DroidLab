package dev.droidlab.agent

import kotlin.test.Test
import kotlin.test.assertNotNull

/** ZXing's CaptureActivity needs AndroidX at runtime; without it "Scan invite QR" kills the app. */
class ScannerDependenciesTest {
    @Test
    fun androidxCoreIsPackaged() {
        assertNotNull(Class.forName("androidx.core.content.ContextCompat"))
    }
}
