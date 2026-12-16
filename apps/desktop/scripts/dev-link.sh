#!/bin/sh
# Links a running copy of the app (dev-run.sh) to a running test peer (dev-peer.sh), which
# plays the phone: presses "Link this device", waits for the code and hands it to the peer.
#
#   apps/desktop/scripts/dev-link.sh <run-dir> <phone-peer-dir>
set -eu
here=$(cd "$(dirname "$0")" && pwd)
run=${1:?usage: dev-link.sh <run-dir> <phone-peer-dir>}
phone=${2:?usage: dev-link.sh <run-dir> <phone-peer-dir>}
rm -f "$run/link-code"
"$here/dev-drive.sh" "$run" "press Link this device"
i=0
while [ ! -s "$run/link-code" ] && [ "$i" -lt 100 ]; do
  sleep 0.2
  i=$((i + 1))
done
[ -s "$run/link-code" ] || { echo "the app showed no link code" >&2; exit 1; }
printf 'link %s\n' "$(cat "$run/link-code")" >> "$phone/commands"
rm -f "$run/link-code"
i=0
while [ "$i" -lt 100 ]; do
  case $("$here/dev-drive.sh" "$run" state) in
    *linked=true*) echo linked; exit 0 ;;
  esac
  sleep 0.3
  i=$((i + 1))
done
echo "the link didn't finish" >&2
exit 1
