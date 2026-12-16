# accesskit_macos 0.27.2, patched

This is the crates.io release of `accesskit_macos` 0.27.2 (MIT OR Apache-2.0, AccessKit
contributors), with one change: `Role::Heading` is reported to AppKit as `AXHeading`, the role
Chromium and WebKit report. The release reports `Heading`, which VoiceOver does not treat as a
heading, so the rotor's Headings list and VO-Command-H skip it. AccessKit's main branch still
has the bug.

Found by the M0 accessibility gate (`SONGBIRD_AX_CHECK=1 cargo run --example a11y_gate`,
docs/reports/PHX-M0.md). `apps/desktop/Cargo.toml` patches crates.io with this copy. Remove
the patch once an AccessKit release carries the fix.
