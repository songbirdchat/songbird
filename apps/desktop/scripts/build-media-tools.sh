#!/usr/bin/env bash
# Build the independent command-line tools used by the desktop video editor.
# No system install. Also shipped, with the original archives, for offline rebuilding.
set -euo pipefail
export LC_ALL=C TZ=UTC SOURCE_DATE_EPOCH=1704067200 ZERO_AR_DATE=1
unset PKG_CONFIG_PATH PKG_CONFIG_SYSROOT_DIR PKG_CONFIG_LIBDIR
unset CFLAGS CPPFLAGS CXXFLAGS LDFLAGS LIBRARY_PATH CPATH
here=$(cd "$(dirname "$0")" && pwd)
target=${SONGBIRD_MEDIA_TARGET:-native}
default="$here/../target/songbird-media"
case "$target:$(uname -s):$(uname -m)" in
  native:*) ;;
  windows-arm64:Darwin:arm64) default="$default/windows-arm64" ;;
  *) echo "Unsupported cross-build host or target" >&2; exit 1 ;;
esac
root=${1:-"$default"}
jobs=${SONGBIRD_MEDIA_JOBS:-3}
[[ $jobs =~ ^[1-9][0-9]*$ ]] || { echo "Invalid build parallelism" >&2; exit 1; }
mkdir -p "$root/download"
root=$(cd "$root" && pwd)
[[ "$root" != *" "* ]] || { echo "Use a media build directory without spaces" >&2; exit 1; }
ff=ffmpeg-9.1.tar.xz
x=b35605ace3ddf7c1a5d67a2eb553f034aef41d55
encoder="x264-$x.tar.gz"
pkg=pkgconf-3.0.11.tar.xz
exe=
options=(--enable-static)
xoptions=(--enable-static)
case "$(uname -s):$(uname -m)" in
  Darwin:arm64) export MACOSX_DEPLOYMENT_TARGET=12.0 ;;
  Linux:x86_64|Linux:aarch64) ;;
  MINGW*:x86_64|MSYS*:x86_64)
    case "${MSYSTEM:-}" in
      UCRT64|MINGW64) ;;
      *) echo 'Use an MSYS2 UCRT64 or MINGW64 shell' >&2; exit 1 ;;
    esac
    exe=.exe
    options+=(--target-os=mingw32 --extra-ldflags="-static -static-libgcc -Wl,--no-insert-timestamp")
    ;;
  *) echo 'Unsupported desktop media target' >&2; exit 1 ;;
esac
work=$(mktemp -d "$root/build.XXXXXXXX")
trap 'rm -rf "$work"' EXIT
export TMPDIR="$work/tmp" GIT_CEILING_DIRECTORIES="$work"
mkdir "$TMPDIR" "$work/bin" "$work/source"
prefix="$work/local"

hash() {
  if command -v sha256sum >/dev/null; then sha256sum "$1"; else shasum -a 256 "$1"; fi | cut -d' ' -f1
}
verified_archive() {
  local name=$1 digest=$2 url=$3 dest=$4 file
  file="$root/download/$name"
  if [[ -f "$here/$name" ]]; then
    file="$here/$name"
  elif [[ ! -f "$file" ]]; then
    [[ ${SONGBIRD_MEDIA_OFFLINE:-0} != 1 ]] || { echo "Missing offline input: $name" >&2; exit 1; }
    curl -q --fail --silent --show-error --location --proto '=https' --proto-redir '=https' \
      --tlsv1.2 --retry 3 --max-time 240 --output "$work/$name" "$url"
    [[ $(hash "$work/$name") == "$digest" ]] || { echo "Checksum mismatch for $name" >&2; exit 1; }
    mv "$work/$name" "$file"
  fi
  cp "$file" "$dest"
  [[ $(hash "$dest") == "$digest" ]] || { echo "Checksum mismatch for $name" >&2; exit 1; }
}
fetch() {
  local name=$1 digest=$2 url=$3
  verified_archive "$name" "$digest" "$url" "$work/source/$name"
  printf '%s  %s\n' "$digest" "$name" >> "$work/source/SHA256SUMS"
  tar -xf "$work/source/$name" -C "$work"
}
fetch "$ff" 1a4d394ae63d190a526cd052eb4415c156b5c5e2df37efab41a7de0b8fde2433 "https://ffmpeg.org/releases/$ff"
fetch "$encoder" cd71a7515b0e9a012e1ac9b1f8415bebcaf6fc97d4db32286642ac4c0fbe24f9 \
  "https://code.videolan.org/videolan/x264/-/archive/$x/$encoder"
fetch "$pkg" d0cd841bc8e55b9da888106c00dc256d05b7d1d8e5a46f4be4eb4c5125bd2dc4 "https://distfiles.ariadne.space/pkgconf/$pkg"

# Keep FFmpeg's dependency resolution private to this build, including on a
# machine with shared platform FFmpeg and x264 packages already installed.
(
  cd "$work/pkgconf-3.0.11"
  ./configure --prefix="$prefix" --disable-shared --enable-static
  make -j"$jobs"
  make install
)
export PKG_CONFIG_LIBDIR="$prefix/lib/pkgconfig" PKG_CONFIG_PATH="$prefix/lib/pkgconfig"
# pkgconf classifies its own prefix as system paths. Keep these private
# flags so FFmpeg actually links the static archive built above.
export PKG_CONFIG_ALLOW_SYSTEM_CFLAGS=1 PKG_CONFIG_ALLOW_SYSTEM_LIBS=1
export PATH="$prefix/bin:$PATH" PKG_CONFIG=pkgconf
# pkgconf above runs on the build host. Only the media tools target Windows.
if [[ $target == windows-arm64 ]]; then
  unset MACOSX_DEPLOYMENT_TARGET SDKROOT
  llvm=llvm-mingw-20261215-ucrt-macos-universal
  verified_archive "$llvm.tar.xz" b4351e7d29b9b0a706802a29e9006b0c617e06608d8d781d521d463c783bf46c \
    "https://github.com/mstorsjo/llvm-mingw/releases/download/20261215/$llvm.tar.xz" "$work/compiler.tar.xz"
  tar -xf "$work/compiler.tar.xz" -C "$work"
  export PATH="$work/$llvm/bin:$PATH"
  cross=aarch64-w64-mingw32
  # Include the upstream runtime notices, without redistributing the toolchain.
  cp "$work/$llvm/LICENSE.TXT" "$work/source/LLVM-LICENSE.TXT"
  cp "$work/$llvm/$cross/share/mingw32"/COPYING* "$work/source/"
  exe=.exe
  xoptions+=(--host="$cross" --cross-prefix="$cross-")
  options+=(--enable-cross-compile --target-os=mingw32 --arch=aarch64 --cross-prefix="$cross-"
    --disable-pthreads --enable-w32threads --extra-ldflags="-static -Wl,--no-insert-timestamp")
fi
(
  cd "$work/x264-$x"
  trap 'if [[ -f config.log ]]; then cp config.log "$root/x264-config.log"; fi' EXIT
  ./configure --prefix="$prefix" "${xoptions[@]}" --enable-pic --disable-cli \
    --disable-opencl --disable-bashcompletion --bit-depth=8 --chroma-format=420
  make -j"$jobs"
  make install-lib-static
)
(
  cd "$work/ffmpeg-9.1"
  trap 'if [[ -f ffbuild/config.log ]]; then cp ffbuild/config.log "$root/ffmpeg-config.log"; fi' EXIT
  ./configure --disable-autodetect --disable-network --disable-everything \
    --disable-shared --disable-doc --disable-debug --disable-avdevice \
    --disable-ffplay --enable-ffmpeg --enable-ffprobe --enable-gpl --enable-libx264 \
    --pkg-config="$PKG_CONFIG" --pkg-config-flags=--static \
    --enable-protocol=file --enable-demuxer=mov --enable-muxer=mp4,image2 \
    --enable-parser=h264,hevc,aac --enable-decoder=h264,hevc,aac,mjpeg \
    --enable-encoder=libx264,aac,mjpeg --enable-bsf=aac_adtstoasc \
    --enable-filter=scale,crop,setsar,transpose,hflip,vflip,eq,hue,colorbalance,fps,format,aresample,aformat,trim,atrim,null,anull \
    "${options[@]}"
  make -j"$jobs" "ffmpeg$exe" "ffprobe$exe"
  cp "ffmpeg$exe" "ffprobe$exe" "$work/bin/"
  cp COPYING.GPLv2 LICENSE.md "$work/source/"
)
cp "$work/x264-$x/COPYING" "$work/source/x264-COPYING"
cp "$work/x264-$x/AUTHORS" "$work/source/x264-AUTHORS"
cp "$here/build-media-tools.sh" "$here/media-tools-notice.txt" "$work/source/"
if [[ $target == windows-arm64 ]]; then
  # The host cannot run PE executables. Verify the configured components
  # here, then run the packaged smoke test on Windows itself.
  components="$work/ffmpeg-9.1/config_components.h"
  for key in LIBX264_ENCODER H264_DECODER HEVC_DECODER AAC_DECODER AAC_ENCODER MJPEG_ENCODER \
    MOV_DEMUXER MP4_MUXER IMAGE2_MUXER FILE_PROTOCOL; do
    grep -qx "#define CONFIG_$key 1" "$components" || { echo "Missing $key" >&2; exit 1; }
  done
  awk '/^#define CONFIG_.*_FILTER 1$/ {print " " tolower(substr($2,8,length($2)-14)) " "}' "$components" >"$work/filters"
else
  "$work/bin/ffmpeg$exe" -hide_banner -version
  "$work/bin/ffprobe$exe" -hide_banner -version
  "$work/bin/ffmpeg$exe" -hide_banner -filters >"$work/filters"
fi
# Refuse a partial configuration or a dynamically linked media library.
# A developer machine's libraries must never mask an incomplete package.
for program in "$work/bin/ffmpeg$exe" "$work/bin/ffprobe$exe"; do
  case "$target:$(uname -s)" in
    windows-arm64:*)
      headers=$(llvm-readobj --file-headers --coff-imports "$program")
      grep -q 'Machine: IMAGE_FILE_MACHINE_ARM64 ' <<< "$headers" || { echo "Wrong PE architecture" >&2; exit 1; }
      deps=$(grep 'Name: .*\.[Dd][Ll][Ll]' <<< "$headers")
      printf '%s\n' "$deps"
      ;;
    native:Darwin) deps=$(otool -L "$program" | tail -n +2)
            if printf '%s\n' "$deps" | grep -Ev '^[[:space:]]+/(usr/lib|System/Library)/'; then
              echo "Non-system macOS dependency" >&2; exit 1
            fi ;;
    native:Linux) deps=$(readelf -d "$program" | grep NEEDED) ;;
    *) deps=$(objdump -p "$program" | grep 'DLL Name') ;;
  esac
  if grep -Eiq '(lib)?(avcodec|avformat|avutil|avfilter|swscale|swresample|x264|winpthread|gcc_s|stdc[+][+])|msys-2' <<< "$deps"; then
    echo "Unexpected shared dependency for $program" >&2; exit 1
  fi
done
for filter in scale crop setsar transpose hflip vflip eq hue colorbalance fps aresample; do
  grep -Eq "[[:space:]]$filter[[:space:]]" "$work/filters" || { echo "Missing $filter" >&2; exit 1; }
done
bin=${2:-"$root/bin"}
source_dir=${3:-"$root/source"}
mkdir -p "$bin" "$source_dir"
install -m 755 "$work/bin/ffmpeg$exe" "$work/bin/ffprobe$exe" "$bin/"
cp "$work"/source/* "$source_dir/"
