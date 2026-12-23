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
        // The app's real id, the NSH app's: installing it replaces the NSH app.
        applicationId = "chat.songbird.app"
        testInstrumentationRunner = if (providers.gradleProperty("linkedJourneys").orNull == "true") {
            "chat.songbird.qa.LinkedJourneys"
        } else {
            "chat.songbird.qa.LocalJourneys"
        }
        minSdk = 33
        targetSdk = 36
        // Raised for every build testers get (docs/RUNBOOKS/android-testers.md): Android
        // installs an update only over a lower versionCode signed by the same key.
        versionCode = 12
        versionName = "0.1.1"
        ndk { abiFilters += "arm64-v8a" }
    }

    // The release key lives outside the repository: its path and password come from
    // the environment, so a checkout alone can't sign. Without them, release builds come out
    // unsigned (CI), which no phone installs.
    val releaseKeystore = System.getenv("SONGBIRD_ANDROID_KEYSTORE")
    if (releaseKeystore != null) {
        signingConfigs {
            create("release") {
                storeFile = file(releaseKeystore)
                storePassword = System.getenv("SONGBIRD_ANDROID_KEYSTORE_PASSWORD")
                    ?: error("set SONGBIRD_ANDROID_KEYSTORE_PASSWORD with SONGBIRD_ANDROID_KEYSTORE")
                keyAlias = System.getenv("SONGBIRD_ANDROID_KEY_ALIAS") ?: "songbird"
                keyPassword = storePassword
                enableV1Signing = false
                enableV2Signing = true
                enableV3Signing = true
            }
        }
    }

    buildTypes {
        getByName("release") {
            if (releaseKeystore != null) signingConfig = signingConfigs.getByName("release")
        }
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
    implementation("androidx.compose.animation:animation")
    implementation("androidx.activity:activity-compose:1.13.0")
    implementation("androidx.lifecycle:lifecycle-process:2.10.0")
    // CameraX (Apache-2.0, AndroidX): the scanner, photos, videos and calls' camera, on the device,
    // no Play Services, no ML Kit.
    val camerax = "1.6.2"
    implementation("androidx.camera:camera-core:$camerax")
    implementation("androidx.camera:camera-camera2:$camerax")
    implementation("androidx.camera:camera-lifecycle:$camerax")
    implementation("androidx.camera:camera-view:$camerax")
    // Videos taken in the composer's camera.
    implementation("androidx.camera:camera-video:$camerax")
    // ZXing's core (Apache-2.0, plain Java): QR codes drawn and read on the device.
    implementation("com.google.zxing:core:3.5.3")
    // UnifiedPush (Apache-2.0): pushes through the user's own distributor, no Google services
    implementation("org.unifiedpush.android:connector:3.3.6")
    // Firebase Cloud Messaging: the default wake-up where Google Play services run, as
    // most phones have; a UnifiedPush distributor, once installed, replaces it. Configured from
    // res/values/firebase.xml (no google-services plugin); no Analytics.
    implementation(platform("com.google.firebase:firebase-bom:35.3.0"))
    implementation("com.google.firebase:firebase-messaging")
    // Google Play Billing: plans bought in Play, verified by Songbird's billing service.
    implementation("com.android.billingclient:billing:9.1.0")
    // libwebrtc's Java half, built with the core's native half: calls' audio, cameras
    // and screen capture.
    implementation(files(core.resolve("libs/libwebrtc.jar")))
    // ML Kit Subject Segmentation: the sticker maker's automatic cut-out of a photo's
    // subject, run on the device by Google Play services; no picture leaves the phone. Without
    // Play services (or before its model is fetched) the maker keeps its manual tools.
    implementation("com.google.android.gms:play-services-mlkit-subject-segmentation:16.0.0-beta1")
    // Airbnb's Lottie for Compose (Apache-2.0): plays a lone emoji's animation from
    // Google's Animated Noto Emoji, which the core carries; nothing is fetched.
    implementation("com.airbnb.android:lottie-compose:6.7.1")
    // BoltFFI's Kotlin bindings run streams and async calls on coroutines.
    implementation("org.jetbrains.kotlinx:kotlinx-coroutines-android:1.9.0")
}
