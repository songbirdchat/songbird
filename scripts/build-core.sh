#!/usr/bin/env bash
# Builds the core for the phone apps (D-0190): crates/songbird-ffi through BoltFFI (D-0191).
# The bindings and libraries are generated here, never committed, so they can't drift from the
# crate.
#   scripts/build-core.sh ios [release|dev]  → target/boltffi/apple
#       lib/iphoneos/ and lib/iphonesimulator/libsongbird_ffi.a, swift/ (the bindings), and
#       include/ (the C module SongbirdCoreFFI) for apps/ios-native
#   scripts/build-core.sh android            → target/boltffi/android
#       jniLibs/arm64-v8a/libsongbird_ffi.so (with BoltFFI's JNI glue) and kotlin/ for
#       apps/android-native; needs ANDROID_HOME with an NDK
set -euo pipefail
root=$(cd "$(dirname "$0")/.." && pwd)
ffi="$root/crates/songbird-ffi"

case "${1:-}" in
ios)
  profile=${2:-release}
  dir=$([ "$profile" = dev ] && echo debug || echo "$profile")
  out="$root/target/boltffi/apple"
  export IPHONEOS_DEPLOYMENT_TARGET=17.0
  for target in aarch64-apple-ios aarch64-apple-ios-sim; do
    cargo build --manifest-path "$root/Cargo.toml" -p songbird-ffi --profile "$profile" --target "$target"
  done
  rm -rf "$out" && mkdir -p "$out/lib/iphoneos" "$out/lib/iphonesimulator" "$out/swift" "$out/include"
  cp "$root/target/aarch64-apple-ios/$dir/libsongbird_ffi.a" "$out/lib/iphoneos/"
  cp "$root/target/aarch64-apple-ios-sim/$dir/libsongbird_ffi.a" "$out/lib/iphonesimulator/"
  (cd "$ffi" && boltffi generate swift -o "$out/swift")
  mv "$out/swift/boltffi.h" "$out/include/"
  printf 'module SongbirdCoreFFI {\n    header "boltffi.h"\n    export *\n}\n' > "$out/include/module.modulemap"
  ;;
android)
  : "${ANDROID_HOME:?set ANDROID_HOME to the Android SDK}"
  export ANDROID_NDK_HOME=${ANDROID_NDK_HOME:-$(ls -d "$ANDROID_HOME"/ndk/* | sort -V | tail -1)}
  (cd "$ffi" && boltffi pack android --release --deny-skipped)
  ;;
*)
  echo "usage: scripts/build-core.sh ios [release|dev] | android" >&2
  exit 2
  ;;
esac
