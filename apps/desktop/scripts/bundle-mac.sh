#!/bin/sh
# Makes Songbird.app from a built binary: the bundle macOS wants before it lets an app send
# notifications, add itself as a login item or show its own icon in the Dock.
#
#   scripts/bundle-mac.sh [path/to/songbird] [path/to/out-dir]
#
# With no arguments it takes target/release/songbird, else target/debug/songbird, and writes
# target/bundle/Songbird.app. The usage texts, the bundle's id and the entitlements are in
# scripts/macos.json, word for word NSH's manifest's, the same texts the phones use.
# The bundle is not signed: Developer ID signing and notarisation are the owner's (with
# Songbird.entitlements, written beside the bundle).
set -eu
if [ "${SONGBIRD_MEDIA_TARGET:-native}" != native ]; then
  echo "bundle-mac: refusing to package cross-compiled video tools" >&2
  exit 1
fi

here=$(cd "$(dirname "$0")/.." && pwd)
binary=${1:-}
if [ -z "$binary" ]; then
  for candidate in "$here/target/release/songbird" "$here/target/debug/songbird"; do
    if [ -x "$candidate" ]; then
      binary=$candidate
      break
    fi
  done
fi
if [ -z "$binary" ] || [ ! -x "$binary" ]; then
  echo "bundle-mac: no built binary; run cargo build --bin songbird first" >&2
  exit 1
fi
# A development build (the `dev-tls` feature: the development driver, the file vault key, a
# development backend's CA) is never bundled by accident: its binary names the file key's switch.
# SONGBIRD_DEV_BUNDLE=1 bundles one on purpose, for this machine only.
if [ "${SONGBIRD_DEV_BUNDLE:-}" != 1 ] && LC_ALL=C grep -aq SONGBIRD_DEV_FILE_VAULT_KEY "$binary"; then
  echo "bundle-mac: $binary is a development build (dev-tls); build without it, or set SONGBIRD_DEV_BUNDLE=1" >&2
  exit 1
fi
out=${2:-"$here/target/bundle"}
mkdir -p "$out"
stage=$(mktemp -d "$out/.songbird.XXXXXXXX")
trap 'rm -rf "$stage"' EXIT
app="$stage/Songbird.app"
version=$(sed -n 's/^version = "\(.*\)"/\1/p' "$here/Cargo.toml" | head -1)

mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
cp "$binary" "$app/Contents/MacOS/songbird"

# The icon: NSH's macOS icon at every size the Dock and Finder ask for.
icons="$stage/Songbird.iconset"
mkdir -p "$icons"
for size in 16 32 128 256 512; do
  double=$((size * 2))
  sips -z "$size" "$size" "$here/assets/icon/icon-macos.png" --out "$icons/icon_${size}x${size}.png" >/dev/null
  sips -z "$double" "$double" "$here/assets/icon/icon-macos.png" --out "$icons/icon_${size}x${size}@2x.png" >/dev/null
done
iconutil -c icns "$icons" -o "$app/Contents/Resources/Songbird.icns"

# The tones, where the notification centre looks for a notification's sound.
cp "$here"/assets/sounds/*.wav "$app/Contents/Resources/"

python3 - "$here/scripts/macos.json" "$app/Contents/Info.plist" "$stage/Songbird.entitlements" "$version" <<'EOF'
import json, plistlib, sys

manifest, plist_path, entitlements_path, version = sys.argv[1:5]
with open(manifest, encoding="utf-8") as f:
    m = json.load(f)
info = {
    "CFBundleName": m["name"],
    "CFBundleDisplayName": m["name"],
    "CFBundleIdentifier": m["id"],
    "CFBundleExecutable": "songbird",
    "CFBundleIconFile": "Songbird",
    "CFBundlePackageType": "APPL",
    "CFBundleInfoDictionaryVersion": "6.0",
    "CFBundleShortVersionString": version,
    "CFBundleVersion": str(m.get("build", 1)),
    "LSMinimumSystemVersion": "12.0",
    "LSApplicationCategoryType": "public.app-category.social-networking",
    "NSHighResolutionCapable": True,
    "NSSupportsAutomaticGraphicsSwitching": True,
    "NSPrincipalClass": "NSApplication",
}
info.update(m["infoPlist"])
with open(plist_path, "wb") as f:
    plistlib.dump(info, f)
with open(entitlements_path, "wb") as f:
    plistlib.dump(m["entitlements"], f)
EOF

# Only an explicitly local development bundle may omit the video tools.
if [ "${SONGBIRD_DEV_BUNDLE:-}" != 1 ]; then
  "$here/scripts/build-media-tools.sh" "$here/target/songbird-media" \
    "$app/Contents/Helpers" "$app/Contents/Resources/MediaSources" >&2
fi

# Leave a previous bundle intact if building either helper fails.
rm -rf "$out/Songbird.app"
mv "$app" "$out/Songbird.app"
mv "$stage/Songbird.entitlements" "$out/Songbird.entitlements"
echo "$out/Songbird.app"
