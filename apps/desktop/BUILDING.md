# Native desktop verification

Use the Rust version in `rust-toolchain.toml` from the desktop directory.
Install the Protocol Buffers compiler (`protoc`) on the build host for libsignal.
Use a fresh development checkout and an empty account directory for testing.
Keep the desktop lockfile, the WebRTC archive and the SQLCipher provider in sync.

## Linux

Install the native packages listed in the desktop job in
[ci.yml](../../.github/workflows/ci.yml), plus Python 3, CMake, Perl, curl,
unzip and shasum. Run the following from the repository root.

```sh
apps/desktop/scripts/build-linux.sh --features dev-shots
```

The helper checks the WebRTC archive, locates the pinned AWS-LC artifact through
Cargo, stages the corresponding prefixed headers for SQLCipher, runs the
desktop library tests and builds the binary. The generated symbol prefix
keeps the database provider separate from WebRTC's bundled library. Use a
native host build. Cross-compilation and release packaging need separate checks.

On the Ubuntu ARM64 VM the virtual Vulkan device sometimes stalled before the
first window. For a diagnostic run with Mesa's software renderer, set
`VK_DRIVER_FILES=/usr/share/vulkan/icd.d/lvp_icd.json` and
`LIBGL_ALWAYS_SOFTWARE=1` for the process only. This does not measure native GPU
performance. Use the VM's own desktop session and Wayland display.

## Windows on ARM64

Use Visual Studio 2022 native ARM64 tools with the Windows SDK, CMake, Ninja,
LLVM and clang-cl. Open an ARM64 developer command prompt in this directory.
Set `LIBCLANG_PATH` to the directory containing the ARM64 libclang DLL and
put it on PATH. Set `LK_CUSTOM_WEBRTC` to the extracted win-arm64-release
directory from [the pinned fetcher](../../scripts/fetch-libwebrtc.sh).
The archive must match [the recorded SHA-256](../../supply-chain/libwebrtc.sha256).

The desktop Cargo configuration matches WebRTC's C++ runtime. It also keeps
Windows SDK macros from replacing AWS-LC type names in the SQLCipher build.
Unset pre-existing CFLAGS and CXXFLAGS overrides for this target.
From the desktop directory, fetch the exact dependency source and build its
native provider. Set `AWS_SRC` to the absolute path of the `aws-lc` directory
inside the Cargo registry's `aws-lc-sys` package at the version in Cargo.lock.

```bat
cargo fetch --locked --target aarch64-pc-windows-msvc
set "CC_aarch64_pc_windows_msvc=clang-cl.exe"
set "CXX_aarch64_pc_windows_msvc=clang-cl.exe"
set "AWS_LC_SYS_CMAKE_BUILDER=1"
cmake -S "%AWS_SRC%" -B target\provider -G Ninja -DCMAKE_BUILD_TYPE=Release -DBUILD_TESTING=OFF -DBUILD_TOOL=OFF -DBUILD_LIBSSL=OFF -DDISABLE_GO=ON -DDISABLE_PERL=ON -DBUILD_SHARED_LIBS=OFF -DCMAKE_C_COMPILER=clang-cl.exe -DCMAKE_CXX_COMPILER=clang-cl.exe
cmake --build target\provider --target crypto --parallel 4
copy /Y target\provider\crypto\crypto.lib target\provider\crypto\libcrypto.lib
set "OPENSSL_INCLUDE_DIR=%AWS_SRC%\include"
set "OPENSSL_LIB_DIR=%CD%\target\provider\crypto"
cargo test --locked --lib
cargo build --locked --bin songbird --features dev-shots
```

Check each command succeeds before continuing. The two OPENSSL variables
are the names consumed by libsqlite3-sys for the AWS-LC headers and archive.
Keep QA builds out of release distribution.
