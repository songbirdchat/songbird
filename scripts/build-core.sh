#!/usr/bin/env bash
# Builds the core for the phone apps: crates/songbird-ffi through BoltFFI.
# The bindings and libraries are generated here, never committed, so they can't drift from the
# crate. songbird-ffi is a workspace of its own (it links libwebrtc for calls), building
# into target/ffi; libwebrtc comes pinned from scripts/fetch-libwebrtc.sh, and on Android
# SQLCipher's crypto is AWS-LC's libcrypto (scripts/build-aws-lc-libcrypto.sh), never OpenSSL.
#   scripts/build-core.sh ios [testflight|testflight-single|release|dev]  → target/boltffi/apple
#       Default: TestFlight (release profile, four sealed slots). Explicit release uses one.
#       lib/iphoneos/ and lib/iphonesimulator/libsongbird_ffi.a, swift/ (the bindings), and
#       include/ (the C module SongbirdCoreFFI) for apps/ios-native
#   scripts/build-core.sh android            → target/boltffi/android
#       jniLibs/arm64-v8a/libsongbird_ffi.so (with BoltFFI's JNI glue) and kotlin/ for
#       apps/android-native; needs ANDROID_HOME with an NDK, and CMake
# With SONGBIRD_DEV_BACKEND=target/dev-tls (from scripts/dev-app-backend.sh --lan), either build
# is a development build: the `dev-tls` feature, and that backend's endpoint and CA baked
# in (SongbirdCore.devConfig). Never for a build that ships.
set -euo pipefail
root=$(cd "$(dirname "$0")/.." && pwd)
ffi="$root/crates/songbird-ffi"
features=()
ios_default=testflight
if [ -n "${SONGBIRD_DEV_BACKEND:-}" ]; then
  # A local backend still defaults to an optimised development build.
  ios_default=release
  if [ "${1:-}" = ios ] && [[ ${2:-} == testflight* ]]; then
    echo "TestFlight cannot use SONGBIRD_DEV_BACKEND" >&2
    exit 2
  fi
  endpoint="$(cd "$root" && cd "$SONGBIRD_DEV_BACKEND" && pwd)/endpoint.json"
  [ -f "$endpoint" ] || { echo "no $endpoint: run scripts/dev-app-backend.sh --lan first" >&2; exit 1; }
  export SONGBIRD_DEV_ENDPOINT="$(cat "$endpoint")"
  # dev-app-backend.sh records the public key alongside the endpoint. The
  # session only uses it for the compiled private host and development CA.
  pin="$(dirname "$endpoint")/token-public.hex"
  if [ -f "$pin" ]; then
    public=$(cat "$pin")
    [[ "$public" =~ ^[0-9a-f]{64}$ ]] || { echo "invalid development backup key" >&2; exit 1; }
    export SONGBIRD_DEV_TOKEN_KEY="$public"
  elif [ -z "${SONGBIRD_DEV_TOKEN_KEY:-}" ]; then
    echo "No development backup key. Restart scripts/dev-app-backend.sh --lan before testing backups." >&2
  fi
  features=(--features dev-tls)
  echo "development build for $(sed 's/.*"api":"\([^"]*\)".*/\1/' "$endpoint")" >&2
fi

case "${1:-}" in
ios)
  profile=${2:-$ios_default}
  if [ "$profile" = testflight ] || [ "$profile" = testflight-single ]; then
    # Both TestFlight variants embed the same reviewed public keys.
    python3 "$root/scripts/check-testflight-kt.py" --push-key
    if [ "$profile" = testflight ]; then
      features=(--features testflight)
      echo "iOS TestFlight core (four sealed slots)" >&2
    else
      features=(--features testflight-kt)
      echo "iOS TestFlight core (one sealed slot)" >&2
    fi
    profile=release
  fi
  dir=$([ "$profile" = dev ] && echo debug || echo "$profile")
  out="$root/target/boltffi/apple"
  export IPHONEOS_DEPLOYMENT_TARGET=17.0
  # From the crate's directory: Cargo reads its .cargo/config.toml (target/ffi) from
  # where it runs, not from --manifest-path. Each target links its own libwebrtc.
  cd "$ffi"
  for pair in aarch64-apple-ios:ios-device-arm64-release aarch64-apple-ios-sim:ios-simulator-arm64-release; do
    (eval "$("$root/scripts/fetch-libwebrtc.sh" "${pair#*:}")" &&
      cargo build --locked --profile "$profile" --target "${pair%%:*}" ${features[@]+"${features[@]}"})
  done
  rm -rf "$out" && mkdir -p "$out/lib/iphoneos" "$out/lib/iphonesimulator" "$out/swift" "$out/include"
  cp "$root/target/ffi/aarch64-apple-ios/$dir/libsongbird_ffi.a" "$out/lib/iphoneos/"
  cp "$root/target/ffi/aarch64-apple-ios-sim/$dir/libsongbird_ffi.a" "$out/lib/iphonesimulator/"
  # The generator expands the crate on this Mac.
  (eval "$("$root/scripts/fetch-libwebrtc.sh" mac-arm64-release)" && boltffi generate swift -o "$out/swift")
  mv "$out/swift/boltffi.h" "$out/include/"
  printf 'module SongbirdCoreFFI {\n    header "boltffi.h"\n    export *\n}\n' > "$out/include/module.modulemap"
  ;;
android)
  : "${ANDROID_HOME:?set ANDROID_HOME to the Android SDK}"
  export ANDROID_NDK_HOME=${ANDROID_NDK_HOME:-$(ls -d "$ANDROID_HOME"/ndk/* | sort -V | tail -1)}
  # The NDK's clang for API 26, named for the C and C++ crates (cc-rs).
  ndk_bin=$(ls -d "$ANDROID_NDK_HOME"/toolchains/llvm/prebuilt/*/bin | head -1)
  export CC_aarch64_linux_android="$ndk_bin/aarch64-linux-android26-clang"
  export CXX_aarch64_linux_android="$ndk_bin/aarch64-linux-android26-clang++"
  export AR_aarch64_linux_android="$ndk_bin/llvm-ar"
  cd "$ffi" # its .cargo/config.toml: target/ffi
  cargo fetch --locked # aws-lc-sys's source, for libcrypto
  aws_lc_env=$(AWS_LC_LOCK="$ffi/Cargo.lock" "$root/scripts/build-aws-lc-libcrypto.sh" aarch64-linux-android)
  eval "$aws_lc_env"
  # The phone's libwebrtc for the phone; a build for this machine (BoltFFI's) links its own.
  eval "$("$root/scripts/fetch-libwebrtc.sh" "$(uname -m | sed 's/arm64/mac-arm64/; s/x86_64/linux-x64/')-release")"
  eval "$("$root/scripts/fetch-libwebrtc.sh" android-arm64-release)"
  # BoltFFI's JNI glue defines JNI_OnLoad, and so does libwebrtc's jni_onload.o: linked whole,
  # they clash. The core links a copy of the verified archive without that one object;
  # the app hands libwebrtc the JavaVM and its context itself at start, through the core's
  # WebRtc.init.
  webrtc="$LK_CUSTOM_WEBRTC_aarch64_linux_android"
  core_webrtc="$root/target/libwebrtc/android-arm64-release-core"
  if [ ! -f "$core_webrtc/lib/libwebrtc.a" ] || [ "$webrtc/lib/libwebrtc.a" -nt "$core_webrtc/lib/libwebrtc.a" ]; then
    rm -rf "$core_webrtc" && mkdir -p "$core_webrtc/lib"
    for entry in "$webrtc"/* "$webrtc"/lib/*; do
      case "$entry" in "$webrtc/lib" | "$webrtc/lib/libwebrtc.a") ;; *) ln -s "$entry" "$core_webrtc/${entry#"$webrtc"/}" ;; esac
    done
    cp "$webrtc/lib/libwebrtc.a" "$core_webrtc/lib/libwebrtc.a.part"
    "$ndk_bin/llvm-ar" d "$core_webrtc/lib/libwebrtc.a.part" jni_onload.o
    mv "$core_webrtc/lib/libwebrtc.a.part" "$core_webrtc/lib/libwebrtc.a"
  fi
  export LK_CUSTOM_WEBRTC_aarch64_linux_android="$core_webrtc" LK_CUSTOM_WEBRTC="$core_webrtc"
  dev_args=()
  [ ${#features[@]} -eq 0 ] || dev_args=(--cargo-arg --features --cargo-arg dev-tls)
  # BoltFFI 0.32.1 otherwise discards Cargo's diagnostics on target build failure.
  if [ "${GITHUB_ACTIONS:-}" = true ]; then dev_args+=(--verbose); fi
  boltffi pack android --release --deny-skipped ${dev_args[@]+"${dev_args[@]}"}
  # libwebrtc's own Java half (renamed livekit.org.webrtc), from the same verified build: the
  # native half in the core calls into it for audio, cameras and screen capture.
  mkdir -p "$root/target/boltffi/android/libs" && cp "$webrtc/libwebrtc.jar" "$root/target/boltffi/android/libs/"
  ;;
*)
  echo "usage: scripts/build-core.sh ios [testflight|testflight-single|release|dev] | android" >&2
  exit 2
  ;;
esac
