// Songbird for Android: Compose over the Rust core. The core comes from
// `scripts/build-core.sh android` (BoltFFI's Kotlin bindings and the arm64 library, in
// target/boltffi/android). The NSH app's Gradle host (apps/android) was removed with it.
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
