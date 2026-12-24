# Desktop video tools

Stage the app with its own local `ffmpeg` and `ffprobe` processes. End users need
no media tool download, package manager or PATH change. The desktop executable
does not link to these programs. Preserve the whole output tree in each installer.

## How Songbird selects the tools

On first edit a background worker looks for a matching FFmpeg and ffprobe
pair in standard locations. The checks use no user media. Both tools must
report the same numeric release (6 or newer). The encoder must list the
required codecs, output formats and filters. A missing tool, timeout or
failed check skips that directory. The last choice is the packaged pair.
Restart the app after changing a system installation.

- macOS checks Homebrew on Apple silicon and Intel, then MacPorts.
- Linux checks /usr/bin and /usr/local/bin.
- Windows checks the bin and full_build/bin directories under Program Files/FFmpeg.

The app never searches the current directory or PATH, mixes programs from
different directories, or downloads tools at runtime. Both paths use the
same restricted local input options. The packaged builds also omit network
support at compile time. A failed edit never switches to sending the original.

## Build the package

Run on the target OS from `apps/desktop`, after building the release executable
without development features. Use a fresh output directory. The macOS script
also accepts the previous two arguments directly.

```sh
# Apple silicon or Linux
scripts/bundle-desktop.sh target/release/songbird target/package

# Windows in MSYS2 UCRT64 or MINGW64
scripts/bundle-desktop.sh target/release/songbird.exe target/package
```

| Platform | Executable | FFmpeg and ffprobe | Sources and notices |
| --- | --- | --- | --- |
| macOS | `Songbird.app/Contents/MacOS/songbird` | `Songbird.app/Contents/Helpers/` | `Songbird.app/Contents/Resources/MediaSources/` |
| Linux | `Songbird/bin/songbird` | `Songbird/lib/songbird/` | `Songbird/share/doc/songbird/MediaSources/` |
| Windows | `Songbird/songbird.exe` | beside the executable | `Songbird/MediaSources/` |

On Windows install the staged Songbird directory in `C:\Program Files\Songbird`.
On Linux install it in `/opt/Songbird`. Use an administrator-owned installation
with regular helper files. For a different managed prefix, set
`SONGBIRD_INSTALL_HELPERS` to the absolute final helper directory when compiling
the app. Runtime environment variables cannot change this path. macOS resolves
the Helpers directory inside the main application bundle.

The commands produce unsigned staging directories. For macOS, sign both
helpers before signing the outer app and notarizing the final package. Keep
the entitlements next to the bundle for that step. `SONGBIRD_DEV_BUNDLE=1`
is reserved for a local macOS development bundle that omits the media build.
Never use that switch for release builds.

## Builder requirements

Use a checkout path without spaces for GNU Make. Output package paths can
contain spaces. The builder requires Bash, GNU Make, tar supporting gzip and
xz, curl, a SHA-256 tool (`sha256sum` or `shasum`) and a native toolchain.

- Apple silicon uses Xcode Command Line Tools, macOS 12 deployment target and
  the system bundle tools. Bundle generation also uses Python 3.
- Linux x86-64 or AArch64 uses GCC, binutils and libc development headers.
- Windows x86-64 uses MSYS2 shell utilities with native MinGW-w64 GCC and
  binutils. The desktop executable can be built with MSVC before staging.
- Both x86-64 targets require NASM for the optimized codec assembly.

The media build uses three jobs by default. Override with `SONGBIRD_MEDIA_JOBS`.
It fetches pinned HTTPS archives to `target/songbird-media/download` on first
use, verifies each SHA-256 even on cache hits, and rebuilds in a fresh private
directory. It bootstraps pkgconf locally, builds a static x264 and restricts
FFmpeg to file I/O and the editor's codecs, containers and filters. It installs
nothing system-wide. Hold the OS, compiler and SDK fixed for repeat builds.
The scripts do not promise identical bytes between toolchain versions.

## Cross-build Windows ARM64 from Apple silicon

Use Xcode Command Line Tools on an Apple silicon Mac. Set the target only for
this command. The first run downloads the media sources and a portable
[LLVM-MinGW UCRT archive](https://github.com/mstorsjo/llvm-mingw/releases/tag/20261215)
into a separate Windows cache. The script verifies every SHA-256 pin before
extraction. The compiler stays in the private build directory during the build.

```sh
SONGBIRD_MEDIA_TARGET=windows-arm64 scripts/build-media-tools.sh
```

For a disconnected builder, transfer the four archives in
`target/songbird-media/windows-arm64/download/` to that same path in its
checkout. The following command refuses to download missing inputs.

```sh
SONGBIRD_MEDIA_TARGET=windows-arm64 SONGBIRD_MEDIA_OFFLINE=1 scripts/build-media-tools.sh
```

Copy `target/songbird-media/windows-arm64/bin/{ffmpeg.exe,ffprobe.exe}` next
to the Windows ARM64 desktop executable, and copy the sibling `source` directory
as `MediaSources`. The two optional output paths after the cache path on the
command line can stage those files directly into a fresh packaging directory.

```sh
SONGBIRD_MEDIA_TARGET=windows-arm64 SONGBIRD_MEDIA_OFFLINE=1 \
  scripts/build-media-tools.sh target/songbird-media/windows-arm64 \
  target/package/Songbird target/package/Songbird/MediaSources
```

The released source directory excludes the compiler. To rebuild with the
packaged script, supply the pinned `llvm-mingw-20261215-ucrt-macos-universal.tar.xz`
in the output directory's `download` subdirectory. Invoke the script from
`MediaSources` with the same target and offline settings. The cross-build
checks configured codecs and filters, ARM64 PE headers and imported DLLs.
Exercise the tools on Windows before signing or distribution.

## Verify the release

A full developer FFmpeg with lavfi, libx264 and libx265 creates test fixtures.
Pass the shipped helpers' directory first. Use an absolute path for the
fixture generator.

```sh
scripts/test-media-tools.sh target/package/Songbird.app/Contents/Helpers /absolute/path/to/ffmpeg
```

The test rejects a corrupted source and checks that only file protocols are
available. It generates an H.264 MP4 and an HEVC MOV with AAC and runs the
shipped programs for metadata, JPEG filmstrips, cropping, rotation, filters,
and trimmed H.264 exports with and without sound. Also run the desktop editor
tests on each release platform.

## Source and notices

The separate GPL tools include x264. Keep `MediaSources` with the package,
including the exact source archives, checksums, upstream license texts,
notice and rebuild script. Follow `media-tools-notice.txt` to rebuild from
the shipped files offline. Refresh the pins and review upstream changes
before changing versions. Review distribution terms and codec patent
licensing with the release owner before publishing. See
[FFmpeg licensing](https://ffmpeg.org/legal.html) and
[VideoLAN x264](https://www.videolan.org/developers/x264.html).

## Test the app with its shipped tools

Run from the desktop crate with the normal WebRTC build environment.
For native Windows use the same environment variables with absolute Windows
paths and the `.exe` suffix. A build machine with full FFmpeg can generate
a synthetic fixture once for offline testing on other hosts.

```sh
ffmpeg -nostdin -f lavfi -i testsrc2=s=480x270:r=30 -f lavfi -i sine=sample_rate=48000 \
  -t 8 -c:v libx264 -c:a aac target/fixture.mp4
export SONGBIRD_FFMPEG="$PWD/target/songbird-media/bin/ffmpeg"
export SONGBIRD_FFPROBE="$PWD/target/songbird-media/bin/ffprobe"
export SONGBIRD_REQUIRE_VIDEO_SMOKE=1 SONGBIRD_VIDEO_SMOKE="$PWD/target/fixture.mp4"
cargo test --locked --lib package_exports_and_prepares_only_the_selected_clip
```

For the full media test suite, additionally set `SONGBIRD_FIXTURE_FFMPEG` to
the absolute path of a full development FFmpeg and set
`SONGBIRD_REQUIRE_VIDEO_TOOLS=1`. Run `cargo test --locked --lib`. Release
builds ignore runtime executable overrides. Repeat the smoke test without
the overrides on a host with a compatible system installation.
