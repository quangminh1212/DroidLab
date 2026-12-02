package dev.droidlab.agent

import kotlin.test.Test
import kotlin.test.assertEquals
import kotlin.test.assertFalse
import kotlin.test.assertNull
import kotlin.test.assertTrue

class ReadinessModelTest {
    private val ready = Snapshot(34, true, true, "192.168.1.5", null, null)

    @Test fun readyWhenEverythingIsOn() = assertTrue(ReadinessModel.ready(ready))

    @Test fun oldAndroidIsNeverReady() {
        val s = ready.copy(sdkInt = 29)
        assertFalse(ReadinessModel.ready(s))
        assertNull(ReadinessModel.computerCommand(s))
    }

    @Test fun nextActionPointsAtFirstMissingStep() {
        assertTrue(ReadinessModel.nextAction(ready.copy(wifiAddress = null)).contains("Wi-Fi"))
        assertTrue(ReadinessModel.nextAction(ready.copy(developerOptionsOn = false)).contains("Build number"))
        assertTrue(ReadinessModel.nextAction(ready.copy(wirelessDebuggingOn = false)).contains("Wireless debugging"))
    }

    @Test fun commandUsesConnectEndpointWhenKnown() {
        val s = ready.copy(connectEndpoint = "192.168.1.5:37123")
        assertEquals("adb connect 192.168.1.5:37123", ReadinessModel.computerCommand(s))
    }

    @Test fun openPairingDialogWinsOverConnect() {
        val s = ready.copy(connectEndpoint = "192.168.1.5:37123", pairingEndpoint = "192.168.1.5:41111")
        assertEquals("droidlab-adb pair 192.168.1.5:41111 <6-digit code>", ReadinessModel.computerCommand(s))
    }

    @Test fun fallsBackToAutoDiscoveryCommand() {
        assertEquals("droidlab-adb connect", ReadinessModel.computerCommand(ready))
    }
}
