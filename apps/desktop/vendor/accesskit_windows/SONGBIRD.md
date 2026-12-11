# accesskit_windows 0.35.2, patched

This is the crates.io release of `accesskit_windows` 0.35.2 (MIT OR Apache-2.0, AccessKit
contributors), with one change: a `Role::Heading` node reports UIA's `HeadingLevel` property
(`HeadingLevel1` to `HeadingLevel9`, ARIA's default of 2 when no level is set). The release
reports no heading level, and NVDA and Narrator tell a heading from text by that property, so
headings read as plain text and heading navigation skips them. AccessKit's main branch still
has the gap.

Found by accessibility testing. `apps/desktop/Cargo.toml` patches
crates.io with this copy. Remove the patch once an AccessKit release carries the fix.
