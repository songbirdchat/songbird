// Songbird for Android: Compose over the Rust core. The core comes from
// `scripts/build-core.sh android` (BoltFFI's Kotlin bindings and the arm64 library, in
// target/boltffi/android). The NSH app's Gradle host (apps/android) was removed with it.
pluginManagement {
    // Resolve the compiler module directly. The plugin marker intermittently
    // fails to resolve on clean CI runners. Keep the requested Kotlin version
    // and the same checksum-verified module and compiler JAR.
    resolutionStrategy {
        eachPlugin {
            if (requested.id.id == "org.jetbrains.kotlin.plugin.compose") {
                requested.version?.let { useModule("org.jetbrains.kotlin:compose-compiler-gradle-plugin:$it") }
            }
        }
    }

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
