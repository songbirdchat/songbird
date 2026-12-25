# Pairwise messaging dependency review

**Status** — Independent audits are pending for the 30 versions below.
[Cargo Vet exemptions](../config.toml) cover only these exact versions.
An upgrade requires new evidence or an explicit review of the new version.
Remove each exemption once a matching audit covers the dependency.

This automated source review covers the 30 registry versions reported by
`cargo vet --locked` at [a052e6e](https://github.com/songbirdchat/songbird/commit/a052e6e1425bf06350d0cb9f7d3849cc9f4f3b49).
It records evidence for reviewers. The exemptions record a decision to accept the outstanding risk.
They grant no certifications or publisher trust. The two Signal Git repositories, cryptographic proofs and
side-channel behavior are outside this review.

## Evidence

- All 30 published archives matched their SHA-256 checksums in the [workspace lockfile](../../Cargo.lock).
  Source inspection focused on build scripts, host access, generated code,
  unsafe operations and the contracts they rely on.
- No advisory or warning matched these exact name/version pairs in the
  [RustSec database snapshot](https://github.com/RustSec/advisory-db/tree/bc59f0e1a3b483937cc168f612e1fee83e0216ec).
  This check ran outside the workspace to avoid repository advisory exclusions.
- `cargo tree -p songbird-app-core -e normal,build` included 24 of the 30
  versions on each of five targets. The six marked **conditional** below
  appeared only when expanding the graph to all targets and features.
  This is a dependency graph comparison. It does not establish which
  functions survive linking.
- Independent probes on Apple silicon with Rust 1.99.1 exercised generated
  bindings and selected APIs. Cross-target graphs were resolved without
  executing code on those targets.

## Review order

Start with build scripts, native bindings and generated code. Then review
the client libraries, including runtime CPU dispatch and memory cleanup.
The **Base** column identifies Cargo Vet's proposed comparison version.
A dash means there was no suggested baseline. The four entries marked
**peer** have prior audit evidence in the configured public sources.
The other 18 comparisons start from [existing exemptions](../config.toml).
Reviewers should inspect those baselines before relying on a delta for a
new production use.

### Build scripts and generated code

| Package | Version | Base | Evidence and remaining checks |
| --- | --- | --- | --- |
| bindgen | 0.73.2 | 0.73.1 (peer) | **Conditional.** In `codegen/mod.rs` the generated bitfield accessors use size-matched integer intermediates and transmutation. Review the layout cache and field offsets with the target C ABI. An opt-in Rust enum requires valid foreign discriminants. The local probe covered integer and Boolean fields. |
| crabgrind | 0.4.0 | 0.2.6 | **Conditional.** The Valgrind build probes local headers and pkg-config, compiles `native.c` and generates bindings in `OUT_DIR`. The print shims use a fixed format. Check request buffer lifetime and termination against the installed Valgrind headers. Native mode passed with 3.25.1 headers. Instrumented execution remains untested. |
| const-str | 1.1.0 | — | Reviewed slice bounds, UTF-8 boundaries and NUL checks in `slice.rs`, `str.rs`, `utf8.rs` and `__ctfe`. Unchecked conversions rely on string fragments, whole character widths or ASCII separators. Exercised Unicode splitting and concatenation. |
| data-encoding-macro | 0.1.21 | — | Declarative macros pass tokens and encoding options to the companion proc macro. Outputs include arrays, slices and static tables. No build script. |
| data-encoding-macro-internal | 0.1.19 | — | Parses compile-time literal tokens into an encoding specification. The declaration name is caller-provided Rust source. Invalid specifications can stop compilation. Exercised Base64 decoding. |
| derive-where | 1.7.0 | — | Check `trait_/common_ord.rs` and `partial_eq.rs`. Unchecked fallbacks rely on discriminant comparisons and generated match coverage. Raw tag reads rely on explicit primitive representations. Exercised ordering within and across tagged variants. |
| num_enum | 0.7.6 | 0.7.2 (peer) | Library changes select the error trait by compiler version. Existing unchecked conversion methods still require valid discriminants. |
| num_enum_derive | 0.7.6 | 0.7.2 (peer) | Reviewed path resolution, attribute merging, discriminants and generated conversions. Exercised checked conversion of known and unknown tags. |
| hax-lib | 0.4.2 | 0.3.7 | **Conditional.** The build script generates backend re-exports under `OUT_DIR`. Proof library files account for much of the diff. The separate Lean documentation script resets a build cache and fetches dependencies outside Cargo. |
| hax-lib | 0.5.1 | 0.3.7 | Checked generated re-exports and the split between ordinary and extraction builds. The Rust changes include proposition and integer helpers. The documentation script is separate from the build. |
| hax-lib-macros | 0.4.2 | 0.3.7 | **Conditional.** Inspected attribute visitors, token forwarding and extraction-only paths. Ordinary builds reject backend-only unsafe expressions at compile time. |
| hax-lib-macros | 0.5.1 | 0.3.7 | Reviewed attribute filtering, syntax rewrites and backend quoting. The extraction-only code is distinct from the ordinary build's fallback macros. |
| hax-lib-macros-types | 0.4.2 | 0.3.7 | **Conditional.** Packaged Rust source matches the baseline. Changes include package metadata, license and lockfile. |
| hax-lib-macros-types | 0.5.1 | 0.3.7 | **Conditional.** The Rust delta adds two metadata variants, `PVInline` and `PVUncheckedResults`. No new host access in the changed code. |
| libcrux-macros | 0.0.5 | 0.0.3 (peer) | Packaged Rust source matches the baseline. Check the updated manifest and proc-macro dependencies separately. |

Peer comparisons use [Mozilla](https://github.com/mozilla/supply-chain/blob/main/audits.toml)
for bindgen and libcrux-macros and [Zcash](https://github.com/zcash/rust-ecosystem/blob/main/supply-chain/audits.toml)
for the num_enum pair. These entries cover earlier versions. A fresh lookup
with the configured sources still reported all 30 gaps.

### Client libraries

| Package | Version | Base | Evidence and remaining checks |
| --- | --- | --- | --- |
| assert_matches | 1.5.0 | — | The macros expand to matches and panic diagnostics. Keep sensitive values out of assertion failures that print Debug output. |
| block-padding | 0.4.2 | — | Checked fixed-size block splitting and the PKCS#7 length and byte checks. Callers must respect raw block size and position contracts to avoid panics. |
| cbc | 0.2.1 | — | Reviewed typed block and parallel buffer handling. The client enables IV cleanup. CBC requires separate authentication by the caller. |
| sorted-vec | 0.8.11 | — | `SortedSet::replace` uses an unchecked index from a successful binary search on the same vector. Unsafe backing-vector access requires preserving order and uniqueness. Tested replacement and insertion. |
| hpke-rs | 0.8.3 | 0.7.0 | Reviewed provider calls, buffer ownership and fallible initialization. `SecretBytes` uses drop cleanup. The RNG provider handles its own sensitive state. Check initialization failures when using the convenience constructor. |
| hpke-rs-crypto | 0.8.1 | 0.7.0 | The provider interface changes include fallible randomness and split KDF traits. Verify error handling and cleanup at the provider boundary. |
| libcrux-hacl-rs | 0.0.8 | 0.0.5 | The delta removes generated code and changes array operations and allocation guards. The existing `util/memzero0.rs` stub provides no erasure guarantee. |
| libcrux-hmac | 0.0.11 | 0.0.8 | Reviewed slice APIs, incremental state and explicit clearing of temporary buffers. Wiping relies on libcrux-secrets. |
| libcrux-intrinsics | 0.0.11 | 0.0.8 | Reviewed build rerun directives, AVX2 annotations and extraction-only vector implementations. SIMD compilation and runtime feature availability are separate checks. |
| libcrux-ml-kem | 0.0.13 | 0.0.10 | Reviewed build flags, runtime dispatch and the new drop tests. The added unsafe test calls pass private-key fields held in `ManuallyDrop` storage. Check the test helper's no-padding contract for each type. |
| libcrux-platform | 0.0.5 | 0.0.3 | Reviewed atomic feature caching, CPUID leaf bounds and OSXSAVE gating of XGETBV. Exercise x86 and fallback dispatch on appropriate hardware. |
| libcrux-secrets | 0.0.9 | 0.0.6 | Reviewed volatile writes through exclusive slice elements, chunk tails and numeric SIMD zero values. The test helper requires initialized storage, no padding and exactly one drop. Exercised byte slices of lengths 0 through 79. Wiping does not extend to prior copies. |
| libcrux-sha2 | 0.0.11 | 0.0.8 | Reviewed state cleanup and the new unsafe SHA-512 drop test. It retains storage, drops in place and reads integer arrays with volatile operations. |
| libcrux-sha3 | 0.0.13 | 0.0.10 | Reviewed XOF state cleanup, vector changes and build rerun conditions. Build flags depend on target architecture and explicit SIMD switches. |
| libcrux-traits | 0.0.11 | 0.0.8 | Reviewed byte wrapper and fallible RNG changes. Reference conversions rely on transparent key, tag and nonce wrappers. |

## Reproducing the review

Use Cargo Vet 0.10.2. To reproduce the original gaps, run the locked
check in a clean checkout of `7b872c4`, before the exemptions. On current
branches the locked check includes the approved exemptions.
Use the published crate sources for both sides of each comparison. For example,

```sh
cargo vet --locked
cargo vet inspect sorted-vec 0.8.11
cargo vet diff bindgen 0.73.1 0.73.2
cargo tree --locked -p songbird-app-core -e normal,build --target aarch64-apple-ios
cargo tree --locked -p songbird-app-core -e normal,build --target all --all-features
```

The other targets were `aarch64-apple-darwin`, `aarch64-linux-android`,
`x86_64-unknown-linux-gnu` and `x86_64-pc-windows-msvc`.

For the binding probe, Clang and bindgen processed the same C struct with
3-bit and 5-bit unsigned fields, a 1-bit Boolean and a trailing unsigned
integer. The probe checked all 512 combinations from C to Rust, inverted
the bitfields with the generated setters and checked the result in C.
The Valgrind probe used real headers after the bundled fallback reported
that the headers were unavailable.

Record a [Cargo Vet audit](https://mozilla.github.io/cargo-vet/built-in-criteria.html)
only after independently verifying the relevant unsafe operations, host
capabilities and generated code. Recheck the locked graph after any version change.
