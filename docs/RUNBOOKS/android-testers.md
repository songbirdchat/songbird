# Android testers (Google Play internal testing, Firebase App Distribution)

How the native Android app (`apps/android-native`) reaches friends who test it, as the iOS app
does through TestFlight, against the `songbird.chat` test server (D-0328).

- **Channel, first choice:** Google Play internal testing (D-0334). Testers install from the Play
  Store through an opt-in link, with no "unknown app" or Play Protect warnings, and get updates
  like any Play app. Up to 100 testers, no review. Personal developer account for now; an
  organization account before launch (the app moves to it by Play's app transfer).
- **Channel, fallback:** Firebase App Distribution in the Firebase project `songbird-6fab1`. Testers get an
  email invite (or a link), install the "App Tester" helper once, and install Songbird from it.
  No Play Console account and no review. Google Play's internal or closed testing comes later,
  once the owner creates the Play Console account (an organization account wants a D-U-N-S
  number; a new personal one must run a 12-tester, 14-day closed test before production).
- **App:** `chat.songbird.app`, arm64 phones (`arm64-v8a` only), Android 13 (API 33) or later.
  It talks to `songbird.chat` out of the box.
- **Push:** Google's push service (FCM) by default. The server's FCM service account
  (`songbird-push@songbird-6fab1`, FCM Admin only) is already on the test server
  (`/opt/songbird/push-secrets/fcm.json`). A phone with a UnifiedPush distributor installed
  (ntfy, for example) is woken through it instead. Every push carries nothing but "fetch".

## What lives where

| What | Where |
| --- | --- |
| Release keystore (PKCS#12, alias `songbird`, RSA 4096, to 2054) | `~/.songbird-secrets/songbird-android-release.jks` (0600), never in the repository |
| Its password | macOS Keychain, service `songbird-android-release-keystore`, account `songbird` |
| Its certificate's SHA-256 | `60:82:F3:47:E3:FC:7E:78:E0:35:26:9F:04:97:0C:55:9F:73:C2:AC:52:B5:D4:11:7A:88:5A:87:79:3A:21:6C` |
| Play upload keystore (PKCS#12, alias `upload`, RSA 4096, to 2054) | `~/.songbird-secrets/songbird-android-upload.jks` (0600), never in the repository; its certificate in `songbird-android-upload-cert.pem` beside it |
| Its password | macOS Keychain, service `songbird-android-upload-keystore`, account `songbird` |
| Its certificate's SHA-256 | `78:EF:FE:31:AC:54:FC:9E:C2:68:43:AF:21:5B:D2:E3:82:3E:D9:CE:E8:9B:08:19:F5:C3:20:78:48:80:FB:D6` |
| Firebase Android app | `1:674537287768:android:319e0c0a547e8b1f4bda2d` ("Songbird Android", package `chat.songbird.app`); its public config in `app/src/main/res/values/firebase.xml` |
| Firebase CLI sign-in | the owner's Google account, `npx firebase-tools login` (kept in `~/.config/configstore`) |

**Back up both keystores and their passwords** (the owner's password manager). Android installs an
update only when it's signed by the same key: lose it and every tester must uninstall (and lose
their chats on the phone) before the next build installs. Play testing later can enrol this same
key as the upload key.

## Google Play internal testing

Play signs what it delivers with the release key above (Play App Signing, our key uploaded once),
so a phone moves between Play, Firebase and APK builds without uninstalling. What's uploaded to
Play is an App Bundle signed with the upload key.

### One-time setup in the Play Console (done 2026-12-16)

Personal developer account "Songbird Chat" (developer ID `8081002310854046566`), app "Songbird"
(app ID `4973421823742778501`), package `chat.songbird.app`, default language en-US, free.

1. **Create app:** name, package (the Console now asks for it here), default language, App, Free,
   and the three declarations (policies, Play App Signing terms, US export laws).
2. **Play App Signing:** creating the app makes Play generate a signing key at once. Before the
   first release, replace it: **Test and release › App integrity › App signing › Change key ›
   Upload a copy of the app signing key.** Download Google's encryption public key and `pepk.jar`
   into an empty folder, then:

   ```bash
   java -jar pepk.jar --keystore=$HOME/.songbird-secrets/songbird-android-release.jks --alias=songbird \
     --keystore-pass="$(security find-generic-password -a songbird -s songbird-android-release-keystore -w)" \
     --output=songbird-release-key.zip --include-cert --rsa-aes-encryption \
     --encryption-key-path=encryption_public_key.pem
   ```

   (`pepk` reads a prompted password only from a terminal; `--keystore-pass` avoids that.) Upload
   the zip in step 4, open step 5 ("create a new upload key"), upload
   `~/.songbird-secrets/songbird-android-upload-cert.pem` in 5c, **Save**, and delete the zip and
   `pepk.jar`. The Digital Asset Links snippet on that page then shows the release key's SHA-256
   (`60:82:F3:47:…:21:6C`).
3. **Testers:** Internal testing › Testers › Create email list "Testers" with the testers' Google
   accounts, tick it, **Save**. Opt-in link:
   `https://play.google.com/apps/internaltest/4701579625116768365`.
4. **App content and store listing:** until they're done, testers see the app as
   "chat.songbird.app (unreviewed)". Play lists what it wants before any public track (privacy
   policy URL, app access with a test invite code, ads, content rating, target audience, data
   safety, foreground-service and full-screen-intent declarations for calls and location).

### Each Play build

1. Raise `versionCode` (one counter for Play and Firebase) and commit it.
2. The internal track uses the same server as TestFlight. Check the reviewed public
   keys against the deployment and supply them when compiling the Android core
   (D-0357). Build the bundle with the upload key.

   ```bash
   export ANDROID_HOME=/opt/homebrew/share/android-commandlinetools JAVA_HOME=/opt/homebrew/opt/openjdk@21
   (
     set -e
     unset SONGBIRD_DEV_BACKEND SONGBIRD_DEV_ENDPOINT
     export SONGBIRD_KT_LOG_KEY="$(python3 -c 'import json; print(json.load(open("config/testflight/kt.json"))["log"])')"
     export SONGBIRD_KT_VRF_KEY="$(python3 -c 'import json; print(json.load(open("config/testflight/kt.json"))["vrf"])')"
     python3 scripts/check-testflight-kt.py --live
     scripts/build-core.sh android
     export SONGBIRD_ANDROID_KEYSTORE=~/.songbird-secrets/songbird-android-upload.jks SONGBIRD_ANDROID_KEY_ALIAS=upload
     SONGBIRD_ANDROID_KEYSTORE_PASSWORD="$(security find-generic-password -a songbird -s songbird-android-upload-keystore -w)"
     export SONGBIRD_ANDROID_KEYSTORE_PASSWORD
     gradle --no-daemon --no-configuration-cache -p apps/android-native bundleRelease
     unset SONGBIRD_ANDROID_KEYSTORE_PASSWORD
     python3 scripts/check-testflight-kt.py --aab apps/android-native/app/build/outputs/bundle/release/app-release.aab
   )
   ```

3. Check it's signed with the upload key:
   `keytool -printcert -jarfile apps/android-native/app/build/outputs/bundle/release/app-release.aab | grep SHA256`.
4. **Internal testing › Create new release**, upload `app-release.aab`, write the release notes,
   **Next › Save and publish**. Version 3 (0.1.0) was the first, on 2026-12-16. Testers already opted in get it as an update within minutes.

### What a Play tester does

1. Opens the opt-in link on the phone, signed in with the Google account on the list, and taps
   **Become a tester**.
2. Taps **Download it on Google Play** and installs Songbird. If a Firebase build is already
   installed, Play updates it in place (same signature).
3. Enters the invite code and signs up, as below.

If the Play Store says the app isn't available, the phone's Play account isn't the one on the
list (Play Store › profile picture shows which), or the opt-in hasn't reached Play yet (wait a few
minutes, then reopen the link).

## Firebase App Distribution: one-time setup (done 2026-12-12)

1. The keystore, made with the JDK's `keytool` (`openjdk@21` from Homebrew), with a random
   40-character password stored only in the Keychain:

   ```bash
   security add-generic-password -a songbird -s songbird-android-release-keystore -w "<password>"
   keytool -genkeypair -keystore ~/.songbird-secrets/songbird-android-release.jks -storetype PKCS12 \
     -alias songbird -keyalg RSA -keysize 4096 -validity 10000 -dname "CN=Songbird, O=Songbird, C=RO"
   ```

2. The Android app registered in Firebase and its configuration read, with the CLI signed in as
   the owner:

   ```bash
   npx -y firebase-tools apps:create ANDROID "Songbird Android" --package-name chat.songbird.app --project songbird-6fab1
   npx -y firebase-tools apps:sdkconfig ANDROID 1:674537287768:android:319e0c0a547e8b1f4bda2d --project songbird-6fab1
   ```

   Its app ID, API key, project ID and sender ID went into `res/values/firebase.xml`. They ship in
   every APK and aren't secrets.
3. The tester group: `npx -y firebase-tools appdistribution:group:create "Friends" friends --project songbird-6fab1`.

## Firebase App Distribution: each build

1. Raise `versionCode` in `apps/android-native/app/build.gradle.kts` (and `versionName` when it
   means something to testers). Commit it.
2. Build the core and the signed release:

   ```bash
   export ANDROID_HOME=/opt/homebrew/share/android-commandlinetools JAVA_HOME=/opt/homebrew/opt/openjdk@21
   scripts/build-core.sh android
   SONGBIRD_ANDROID_KEYSTORE=~/.songbird-secrets/songbird-android-release.jks \
   SONGBIRD_ANDROID_KEYSTORE_PASSWORD="$(security find-generic-password -a songbird -s songbird-android-release-keystore -w)" \
     gradle -p apps/android-native assembleRelease
   ```

   Without the two variables the release APK comes out unsigned (as in CI) and no phone takes it.
3. Check the signature is ours:

   ```bash
   $ANDROID_HOME/build-tools/36.0.0/apksigner verify --print-certs apps/android-native/app/build/outputs/apk/release/app-release.apk | grep SHA-256
   ```

4. Upload, with notes on what changed:

   ```bash
   npx -y firebase-tools appdistribution:distribute apps/android-native/app/build/outputs/apk/release/app-release.apk \
     --app 1:674537287768:android:319e0c0a547e8b1f4bda2d --groups friends --release-notes "What to try in this build"
   ```

   Testers already in the group get an email; new ones are added with
   `--testers "a@example.com,b@example.com"` or in the console, which can also make a public
   invite link (App Distribution → Invite links).

## Invite codes

The test server is invite-only: each new tester needs a code, minted one at a time and sent to
them privately (as for iOS testers):

```bash
deploy/dev-vps/deploy.sh root@162.55.161.212 songbird.chat 162.55.161.212 invite
```

## What a Firebase tester does

1. Opens the invite email on the Android phone, accepts it and signs in with their Google account.
2. Installs the **App Tester** helper when asked (it needs "install unknown apps" allowed once),
   then installs **Songbird** from it. Later builds show up there, and as a notification.
3. Opens Songbird, enters the invite code, signs up and allows notifications; the server is
   `songbird.chat` already.
4. Nothing else for pushes on a phone with Google Play. On a phone without Google services
   (GrapheneOS, LineageOS, …), installs **ntfy** (Google Play or F-Droid), opens it once and
   allows its notifications, then reopens Songbird; Settings › Notifications › Delivery shows
   which one wakes Songbird.

## When something's wrong

- **"App not installed" over an earlier build:** it was signed with another key (a debug build,
  say). Uninstall Songbird first.
- **No pushes, Settings says no push service:** Google Play services are missing or FCM refused
  the token; install ntfy as above. On the server, `docker logs songbird-push` shows FCM's
  answers (an `Unregistered` token is dropped, and the app registers a new one at its next start).
- **Upload refused with 403:** the CLI's sign-in has expired or isn't the owner's; run
  `npx firebase-tools login --reauth`.
- **Several distributors installed:** FCM wakes Songbird until the person picks one in
  Settings › Notifications.
