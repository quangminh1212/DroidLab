package dev.droidlab.agent

/** What the phone currently knows about its own wireless-debugging state. */
data class Snapshot(
    val sdkInt: Int,
    val developerOptionsOn: Boolean,
    val wirelessDebuggingOn: Boolean,
    val wifiAddress: String?,
    /** `host:port` of our `_adb-tls-connect._tcp` service, once NSD has resolved it. */
    val connectEndpoint: String?,
    /** `host:port` of an open `_adb-tls-pairing._tcp` service (pairing dialog showing). */
    val pairingEndpoint: String?,
)

data class Step(val title: String, val done: Boolean, val hint: String)

/** Pure logic, no Android types, so it is unit-tested on the JVM. */
object ReadinessModel {
    const val MIN_SDK = 30

    fun steps(s: Snapshot): List<Step> = listOf(
        Step(
            "Android 11 or newer",
            s.sdkInt >= MIN_SDK,
            "Wireless debugging does not exist before Android 11. On this phone run `adb tcpip 5555` once over a cable, then use Remote access.",
        ),
        Step(
            "On a Wi-Fi network",
            s.wifiAddress != null,
            "Join the same Wi-Fi network as the computer.",
        ),
        Step(
            "Developer options on",
            s.developerOptionsOn,
            "Settings > About phone > tap Build number 7 times.",
        ),
        Step(
            "Wireless debugging on",
            s.wirelessDebuggingOn,
            "Developer options > Wireless debugging.",
        ),
    )

    fun ready(s: Snapshot): Boolean = steps(s).all { it.done }

    /** The command the user should run on the computer, or null when nothing useful can be said. */
    fun computerCommand(s: Snapshot): String? = when {
        !ready(s) -> null
        s.pairingEndpoint != null -> "droidlab-adb pair ${s.pairingEndpoint} <6-digit code>"
        s.connectEndpoint != null -> "adb connect ${s.connectEndpoint}"
        else -> "droidlab-adb connect"
    }

    /** One line telling the user what to do next. */
    fun nextAction(s: Snapshot): String {
        steps(s).firstOrNull { !it.done }?.let { return it.hint }
        return when {
            s.pairingEndpoint != null ->
                "Pairing dialog is open. Read the 6-digit code and run the command on the computer."
            s.connectEndpoint != null ->
                "Ready. Run the command on the computer (first time: pair with a QR code or code)."
            else -> "Wireless debugging is on. Waiting for the connect address..."
        }
    }
}
