#!/usr/bin/env bash
# Run with the UDID of a booted, disposable, signed-out simulator.
set -euo pipefail
cd "$(dirname "$0")/.."
id=${1:?Pass the UDID of a disposable simulator}
[[ "$id" =~ ^[A-Fa-f0-9-]{36}$ ]] || exit 2
derived=${2:-"$PWD/../../target/scene-wake"}
mkdir -p "$derived"
log=$(mktemp "$derived/scene-wake.XXXXXX")
echo "Writing the test log to $log"
xcodegen --spec scene-wake-tests.yml
xcodebuild -project Songbird.xcodeproj -scheme SettingsTests -configuration Debug \
    -destination "id=$id" -derivedDataPath "$derived" -parallel-testing-enabled NO \
    -only-testing:SettingsTests/SceneTests/testSimulatorAppSwitch test >"$log" 2>&1 &
build=$!
await_marker() {
    until grep -Fq "$1" "$log"; do
        if ! kill -0 "$build" 2>/dev/null; then
            tail -15 "$log"
            exit 1
        fi
        sleep 0.2
    done
}
for cycle in 1 2; do
    await_marker "SCENE_TEST_BACKGROUND_$cycle"
    xcrun simctl launch "$id" com.apple.Preferences
    await_marker "SCENE_TEST_RETURN_$cycle"
    xcrun simctl launch "$id" chat.songbird.app
done
wait "$build"
grep 'Test Case .* passed' "$log"
