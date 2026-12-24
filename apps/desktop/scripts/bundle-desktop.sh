#!/usr/bin/env bash
# Stage a native installation. Run this on the target OS.
set -euo pipefail
app=$(cd "$(dirname "$0")/.." && pwd)
case "$(uname -s)" in
  Darwin) exec "$app/scripts/bundle-mac.sh" "$@" ;;
  Linux) exe=; bindir=bin; media=lib/songbird; source_dir=share/doc/songbird/MediaSources ;;
  MINGW*|MSYS*) exe=.exe; bindir=.; media=.; source_dir=MediaSources ;;
  *) echo 'Unsupported desktop platform' >&2; exit 1 ;;
esac
binary=${1:-"$app/target/release/songbird$exe"}
out=${2:-"$app/target/bundle"}
[[ -x "$binary" ]] || { echo "Missing executable: $binary" >&2; exit 1; }
if LC_ALL=C grep -aq SONGBIRD_DEV_FILE_VAULT_KEY "$binary"; then
  echo "Refusing to package a dev-tls executable" >&2
  exit 1
fi
mkdir -p "$out"
[[ ! -e "$out/Songbird" ]] || { echo "Use a fresh output directory" >&2; exit 1; }
stage=$(mktemp -d "$out/.songbird.XXXXXXXX")
trap 'rm -rf "$stage"' EXIT
mkdir -p "$stage/$bindir"
install -m 755 "$binary" "$stage/$bindir/songbird$exe"
"$app/scripts/build-media-tools.sh" "$app/target/songbird-media" "$stage/$media" "$stage/$source_dir" >&2
chmod 755 "$stage"
mv "$stage" "$out/Songbird"
echo "$out/Songbird"
