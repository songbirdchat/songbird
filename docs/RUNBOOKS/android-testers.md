# Android testers (Firebase App Distribution)

How the native Android app (`apps/android-native`) reaches friends who test it, as the iOS app
does through TestFlight, against the `songbird.chat` test server (D-0328).

- **Channel:** Firebase App Distribution in the Firebase project `songbird-6fab1`. Testers get an
  email invite (or a link), install the "App Tester" helper once, and install Songbird from it.
  No Play Console account and no review. Google Play's internal or closed testing comes later,
  once the owner creates the Play Console account (an organization account wants a D-U-N-S
  number; a new personal one must run a 12-tester, 14-day closed test before production).
- **App:** `chat.songbird.app`, arm64 phones (`arm64-v8a` only), Android 8.0 (API 26) or later.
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
| Firebase Android app | `1:674537287768:android:319e0c0a547e8b1f4bda2d` ("Songbird Android", package `chat.songbird.app`); its public config in `app/src/main/res/values/firebase.xml` |
| Firebase CLI sign-in | the owner's Google account, `npx firebase-tools login` (kept in `~/.config/configstore`) |

**Back up the keystore and its password** (the owner's password manager). Android installs an
update only when it's signed by the same key: lose it and every tester must uninstall (and lose
their chats on the phone) before the next build installs. Play testing later can enrol this same
key as the upload key.

## One-time setup (done 2026-12-12)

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

## Each build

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

## What a tester does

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
