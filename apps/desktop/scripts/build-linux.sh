#!/usr/bin/env bash
# Build the native Linux desktop using the same prefixed AWS-LC as the Rust core.
# Run from any directory. Requires clang 21, python3 and the desktop system packages.
set -euo pipefail
cd "$(dirname "$0")/.."
case $(uname -m) in
  aarch64) arch=arm64 ;;
  x86_64) arch=x64 ;;
  *) echo "No pinned Linux WebRTC binary for this CPU" >&2; exit 1 ;;
esac
export CC=${CC:-clang-21} CXX=${CXX:-clang++-21}
../../scripts/fetch-libwebrtc.sh "linux-$arch-release" >/dev/null
LK_CUSTOM_WEBRTC=$(cd "../../target/libwebrtc/linux-$arch-release" && pwd)
export LK_CUSTOM_WEBRTC
# Resolve artifacts through Cargo. A cached directory can include other targets and versions.
metadata=$(mktemp)
trap 'rm -f "$metadata"' EXIT
cargo build --locked -p aws-lc-sys --message-format=json > "$metadata"
prefix=$(python3 - "$metadata" <<'PY'
import json
from pathlib import Path
import shutil
import sys

with open(sys.argv[1]) as f:
    messages = [json.loads(line) for line in f]
art, = [m for m in messages if m["reason"] == "compiler-artifact"
        and m["target"]["name"] == "aws_lc_sys"]
build, = [m for m in messages if m["reason"] == "build-script-executed"
          and m["package_id"] == art["package_id"]]
src = Path(art["manifest_path"]).parent
out = Path(build["out_dir"])
archive, = out.rglob("libaws_lc_*_crypto.a")
dest = out / "sqlcipher"
dest.mkdir(exist_ok=True)
for path in (src / "aws-lc/include", src / "generated-include"):
    shutil.copytree(path, dest / "include", dirs_exist_ok=True)
shutil.copyfile(archive, dest / "libcrypto.a")
print(dest)
PY
)
export OPENSSL_INCLUDE_DIR="$prefix/include" OPENSSL_LIB_DIR="$prefix"
# libsqlite3-sys watches LIBSQLITE3_FLAGS but not its OPENSSL_* variables.
# Invalidate stale provider objects, including on an AWS-LC version change.
provider=$(cksum < "$prefix/include/openssl/boringssl_prefix_symbols.h" | cut -d' ' -f1)
export LIBSQLITE3_FLAGS="${LIBSQLITE3_FLAGS:-} -DSONGBIRD_AWS_LC=$provider"
cargo test --locked --lib
cargo build --locked --bin songbird "$@"
