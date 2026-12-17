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
        // The app's real id, the NSH app's (D-0202): installing it replaces the NSH app.
        applicationId = "chat.songbird.app"
        minSdk = 26
        targetSdk = 36
        // Raised for every build testers get (docs/RUNBOOKS/android-testers.md): Android
        // installs an update only over a lower versionCode signed by the same key.
        versionCode = 4
        versionName = "0.1.0"
        ndk { abiFilters += "arm64-v8a" }
    }

    // The release key lives outside the repository (D-0328): its path and password come from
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
    // no Play Services, no ML Kit (as the NSH app's host, D-0176).
    val camerax = "1.6.2"
    implementation("androidx.camera:camera-core:$camerax")
    implementation("androidx.camera:camera-camera2:$camerax")
    implementation("androidx.camera:camera-lifecycle:$camerax")
    implementation("androidx.camera:camera-view:$camerax")
    // Videos taken in the composer's camera (MSG-50, BE-26).
    implementation("androidx.camera:camera-video:$camerax")
    // ZXing's core (Apache-2.0, plain Java): QR codes drawn and read on the device (D-0252).
    implementation("com.google.zxing:core:3.5.3")
    // UnifiedPush (Apache-2.0): pushes through the user's own distributor, no Google services
    // (D-0176).
    implementation("org.unifiedpush.android:connector:3.3.6")
    // Firebase Cloud Messaging (D-0328): the default wake-up where Google Play services run, as
    // most phones have; a UnifiedPush distributor, once installed, replaces it. Configured from
    // res/values/firebase.xml (no google-services plugin); no Analytics.
    implementation(platform("com.google.firebase:firebase-bom:35.3.0"))
    implementation("com.google.firebase:firebase-messaging")
    // Google Play Billing (D-0178): plans bought in Play, verified by Songbird's billing service.
    implementation("com.android.billingclient:billing:9.1.0")
    // libwebrtc's Java half, built with the core's native half (D-0253): calls' audio, cameras
    // and screen capture.
    implementation(files(core.resolve("libs/libwebrtc.jar")))
    // ML Kit Subject Segmentation (D-0344): the sticker maker's automatic cut-out of a photo's
    // subject, run on the device by Google Play services; no picture leaves the phone. Without
    // Play services (or before its model is fetched) the maker keeps its manual tools.
    implementation("com.google.android.gms:play-services-mlkit-subject-segmentation:16.0.0-beta1")
    // Airbnb's Lottie for Compose (Apache-2.0, D-0348): plays a lone emoji's animation from
    // Google's Animated Noto Emoji, which the core carries; nothing is fetched.
    implementation("com.airbnb.android:lottie-compose:6.7.1")
    // BoltFFI's Kotlin bindings run streams and async calls on coroutines.
    implementation("org.jetbrains.kotlinx:kotlinx-coroutines-android:1.9.0")
}
