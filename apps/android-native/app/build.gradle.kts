plugins {
    id("com.android.application")
    id("org.jetbrains.kotlin.plugin.compose")
}

// The core, packed by `scripts/build-core.sh android` (never committed: it can't drift).
val core = rootDir.resolve("../../target/boltffi/android")
if (!core.resolve("jniLibs/arm64-v8a/libsongbird_ffi.so").exists()) {
    error("the core isn't built: run scripts/build-core.sh android")
}

android {
    namespace = "chat.songbird.app"
    // Compose 2026.11 compiles against Android 17 (API 37.1); the app still targets 36.
    compileSdk { version = release(37) { minorApiLevel = 1 } }

    defaultConfig {
        // Its own id while the NSH app (chat.songbird.app) is the reference on the same phones;
        // it becomes chat.songbird.app when it replaces it (M6, PHX-plan.md).
        applicationId = "chat.songbird.phx"
        minSdk = 26
        targetSdk = 36
        versionCode = 1
        versionName = "0.1.0"
        ndk { abiFilters += "arm64-v8a" }
    }

    buildFeatures { compose = true }

    compileOptions {
        sourceCompatibility = JavaVersion.VERSION_17
        targetCompatibility = JavaVersion.VERSION_17
    }

    sourceSets {
        getByName("main") {
            kotlin.directories.add(core.resolve("kotlin").canonicalPath)
            jniLibs.directories.add(core.resolve("jniLibs").canonicalPath)
        }
    }

    lint {
        abortOnError = true
        checkDependencies = false
    }
}

dependencies {
    val compose = platform("androidx.compose:compose-bom:2026.11.01")
    implementation(compose)
    implementation("androidx.compose.ui:ui")
    implementation("androidx.compose.foundation:foundation")
    implementation("androidx.compose.material3:material3")
    implementation("androidx.activity:activity-compose:1.13.0")
    // BoltFFI's Kotlin bindings run streams and async calls on coroutines.
    implementation("org.jetbrains.kotlinx:kotlinx-coroutines-android:1.9.0")
}
