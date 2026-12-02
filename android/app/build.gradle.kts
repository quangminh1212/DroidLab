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
        minSdk = 30 // Wireless debugging exists from Android 11 (API 30)
        targetSdk = 34
        versionCode = 1
        versionName = "0.1.0"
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
    testImplementation(kotlin("test"))
}
