// DroidLab Agent: the phone-side companion. It does not mirror or inject input yet (M3);
// today it makes cable-free ADB reachable: it shows whether Wireless debugging is ready, the
// ip:port the workstation should connect to, and walks the user through the one-time pairing.

plugins {
    id("com.android.application") version "8.7.3"
    kotlin("android") version "2.0.21"
}

android {
    namespace = "dev.droidlab.agent"
    compileSdk = 34

    defaultConfig {
        applicationId = "dev.droidlab.agent"
        minSdk = 26 // installs on Android 8+; Wireless debugging itself needs 11 (API 30), older phones use `adb tcpip`
        targetSdk = 34
        versionCode = 5
        versionName = "0.1.4"
    }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }
    kotlinOptions { jvmTarget = "17" }
}

dependencies {
    implementation("com.squareup.okhttp3:okhttp:4.12.0")
    implementation("com.journeyapps:zxing-android-embedded:4.3.0")
    // zxing-android-embedded 4.x does not bring AndroidX itself; CaptureActivity crashes with
    // NoClassDefFoundError (ContextCompat) without it.
    implementation("androidx.core:core:1.13.1")
    testImplementation(kotlin("test"))
}
