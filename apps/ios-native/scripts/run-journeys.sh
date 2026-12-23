#!/usr/bin/env bash
# Run only against pinned, disposable local services and a clean, disposable simulator.
# Use a private, ignored output directory. Never print account data or invite contents.
set -euo pipefail
umask 077
cd "$(dirname "$0")/.."
id=$1
action=$2
out=$3
[[ "$id" =~ ^[A-Fa-f0-9-]{36}$ && "$out" == /* ]] || exit 2
mkdir -p "$out"
derived="$out/derived"
app="$derived/Build/Products/Debug-iphonesimulator/Songbird.app"
bundle=chat.songbird.app
# Verify the simulator and the app before install, permission changes or
# launch. The dev-tls Rust core embeds the endpoint JSON (including its CA).
python3 - "$id" "$action" "$app" <<'PYTHON'
import json
import mmap
from pathlib import Path
import subprocess
import sys
from urllib.parse import urlsplit

udid, action, app = sys.argv[1:]
devices = json.loads(subprocess.check_output(["xcrun", "simctl", "list", "devices", "--json"]))["devices"]
if not any(d["udid"] == udid and d["state"] == "Booted"
           and d["name"] in ("Songbird-Journey-Primary", "Songbird-Journey-Peer", "Songbird-Journey-Linked")
           for runtime, entries in devices.items() if ".iOS-" in runtime for d in entries):
    sys.exit("Requires a booted disposable Songbird-Journey-Primary, Songbird-Journey-Peer or Songbird-Journey-Linked simulator")
raw = Path("../../target/dev-tls/endpoint.json").read_bytes().strip()
endpoint = json.loads(raw)
if not endpoint.get("dev_ca") or endpoint.get("proxy") is not None:
    sys.exit("Requires a pinned development CA without a proxy")
for field in ("api", "billing", "ws_addr", "content_relay"):
    value = endpoint[field]
    address = urlsplit(value if "://" in value else "//" + value)
    if (address.hostname not in ("localhost", "127.0.0.1") or not address.port
            or address.username is not None or address.password is not None
            or (field in ("api", "billing") and address.scheme != "https")):
        sys.exit("Only loopback development endpoints may be used")
if action != "build":
    with (Path(app) / "Songbird.debug.dylib").open("rb") as file:
        with mmap.mmap(file.fileno(), 0, access=mmap.ACCESS_READ) as image:
            if image.find(raw) == -1:
                sys.exit("Rebuild with this development endpoint before running simulator tests")
PYTHON
log=$(mktemp "$out/$action.XXXXXX")
echo "Local test log $log"
build=(xcodebuild -project Songbird.xcodeproj -scheme LocalJourneys -configuration Debug
    -destination "id=$id" -derivedDataPath "$derived" -skipPackageUpdates -jobs 4
    -parallel-testing-enabled NO)
case "$action" in
    build)
        xcodegen --spec journeys-tests.yml
        exec "${build[@]}" build-for-testing >"$log" 2>&1 ;;
    fresh)
        xcrun simctl install "$id" "$app"
        tests=(LocalJourneys/FreshJourneys InteractionJourneys/LocalInteractionTests/testReturnFlow) ;;
    denied)
        for service in location photos-add microphone; do
            xcrun simctl privacy "$id" revoke "$service" "$bundle"
        done
        tests=(LocalJourneys/DeniedJourneys) ;;
    enroll)
        # One-use local invite delivered via a private file to avoid test arguments and logs.
        username=$4
        invite=$5
        [[ "$username" == qaapple || "$username" == qaappleb || "$username" == qaapplelock || "$username" == qaapplebackup || "$username" == qaappleread || "$username" == qaapplelinked ]] || exit 2
        tests=(LocalJourneys/AccountJourneys/testEnroll) ;;
    interact) tests=("InteractionJourneys/LocalInteractionTests/$4") ;;
    clean-start) tests=(LocalJourneys/FreshJourneys/testUnsignedMatrix) ;;
    rings) tests=(LocalJourneys/StoryRingTests) ;;
    layouts) tests=(LocalJourneys/FreshJourneys/testStoryGeometryAndAccessibility LocalJourneys/FreshJourneys/testServerInputs) ;;
    batch)
        tests=()
        for test in "${@:4}"; do
            [[ "$test" == test* ]] || exit 2
            tests+=("LocalJourneys/AccountJourneys/$test")
        done
        [[ ${#tests[@]} -gt 0 ]] || exit 2 ;;
    account) tests=("LocalJourneys/AccountJourneys/$4") ;;
    matrix-cycle) tests=(LocalJourneys/AccountJourneys/testBackgroundMatrix) ;;
    cycle) tests=(LocalJourneys/AccountJourneys/testSwitch) ;;
    *) exit 2 ;;
esac
args=()
for test in "${tests[@]}"; do args+=("-only-testing:$test"); done
"${build[@]}" test-without-building -resultBundlePath "$log.xcresult" "${args[@]}" >"$log" 2>&1 &
job=$!
await_marker() {
    until grep -Fq "$1" "$log"; do
        kill -0 "$job" 2>/dev/null || exit 1
        sleep 0.2
    done
}
if [[ "$action" == enroll ]]; then
    await_marker QA_ENROLL_READY
    container=$(xcrun simctl get_app_container "$id" "$bundle" data)
    { printf '%s\n' "$username"; cat "$invite"; } >"$container/tmp/qa-enroll.tmp"
    mv "$container/tmp/qa-enroll.tmp" "$container/tmp/qa-enroll"
elif [[ "$action" == cycle || "$action" == matrix-cycle ]]; then
    await_marker QA_SWITCH_OUT
    xcrun simctl launch "$id" com.apple.Preferences >/dev/null
    await_marker QA_SWITCH_IN
    xcrun simctl launch "$id" "$bundle" >/dev/null
fi
wait "$job"
if grep -q 'Test Case .* skipped' "$log"; then echo 'Missing fixture, test skipped'; exit 1; fi
grep 'Test Case .* passed' "$log"
