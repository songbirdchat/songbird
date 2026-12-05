// Songbird for Android (D-0190): Compose over the Rust core. The core comes from
// `scripts/build-core.sh android` (BoltFFI's Kotlin bindings and the arm64 library, in
// target/boltffi/android); the NSH app in apps/android stays as the reference until parity.
pluginManagement {
    repositories {
        google()
        mavenCentral()
        gradlePluginPortal()
    }
}

dependencyResolutionManagement {
    repositoriesMode.set(RepositoriesMode.FAIL_ON_PROJECT_REPOS)
    repositories {
        google()
        mavenCentral()
    }
}

rootProject.name = "songbird-native"
include(":app")
