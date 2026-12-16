# webrtc-sys-build 0.3.21, patched for Songbird (D-0175)

LiveKit's `webrtc-sys-build` 0.3.21 (Apache-2.0, https://github.com/livekit/rust-sdks),
unchanged except `custom_dir()` in `src/lib.rs`: it reads `LK_CUSTOM_WEBRTC_<target>` (the Rust
target triple with `-` as `_`) before `LK_CUSTOM_WEBRTC`. A build that links a target binary
and a host tool (the iOS core's device and simulator slices, the desktop's build scripts) must
give each its own pinned, checksum-verified libwebrtc (`scripts/fetch-libwebrtc.sh`); without
this one variable named one archive for both.

Patched in by `crates/songbird-ffi/Cargo.toml` and `apps/desktop/Cargo.toml`
(`[patch.crates-io]`). Drop it when upstream reads a per-target variable.
