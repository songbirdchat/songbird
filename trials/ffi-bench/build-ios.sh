#!/usr/bin/env bash
# Builds the binding trial for an iPhone: the Rust libraries for aarch64-apple-ios, each tool's
# Swift bindings, the Xcode project (xcodegen) and the two signed Release apps.
#   trials/ffi-bench/build-ios.sh [TEAM_ID]
# Signing uses the Xcode-managed development profile of TEAM_ID (default: the owner's personal
# team); nothing here enters a password, and Xcode asks for none when the profile exists.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
cd "$here"
team=${1:-69QGT49729}

cargo build --release --target aarch64-apple-ios -p bolt -p uni
# UniFFI reads its metadata from a host build of the same crate.
cargo build --release -p uni -p uniffi-bindgen

gen=ios/Generated
rm -rf "$gen" && mkdir -p "$gen/Bolt" "$gen/Uni"
(cd bolt && boltffi generate swift)
cp bolt/dist/apple/Sources/BoltBoltFFI.swift bolt/dist/apple/Sources/boltffi.h "$gen/Bolt/"
printf 'module BoltFFI {\n    header "boltffi.h"\n    export *\n}\n' > "$gen/Bolt/module.modulemap"
./target/release/uniffi-bindgen-swift --swift-sources --headers --modulemap \
  --module-name uniFFI --modulemap-filename module.modulemap target/release/libuni.dylib "$gen/Uni"

(cd ios && xcodegen generate --quiet)
for scheme in BenchBolt BenchUni; do
  xcodebuild -quiet -project ios/FfiBench.xcodeproj -scheme "$scheme" -configuration Release \
    -sdk iphoneos -destination generic/platform=iOS -derivedDataPath ios/build \
    DEVELOPMENT_TEAM="$team" CODE_SIGN_STYLE=Automatic -allowProvisioningUpdates build
done
ls -l ios/build/Build/Products/Release-iphoneos/*.app/Bench*
