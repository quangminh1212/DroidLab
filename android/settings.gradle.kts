pluginManagement {
    repositories {
        google()
        gradlePluginPortal()
        mavenCentral()
    }
}

dependencyResolutionManagement {
    repositories {
        google()
        mavenCentral()
    }
}

// The protocol core is a plain Kotlin/JVM module. The app depends on it rather than the other
// way round: the wire format must not be able to reach into the application, which is what
// keeps it testable on a developer machine without a device.
rootProject.name = "droidlab-android"
include(":core-protocol")
project(":core-protocol").projectDir = file("core-protocol")
include(":app")
project(":app").projectDir = file("app")
