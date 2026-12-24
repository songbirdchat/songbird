# Interface checks

The [design source](../../design/README.md) defines shared tokens, glyphs, icons, and
sounds. Native clients implement navigation and controls using platform conventions.

## Contrast

Run `python3 docs/design/tools/contrast.py --fails` to check token combinations in
light, dark, and high-contrast themes. Use `--markdown` for the full contrast table.

The checker compares text against a 4.5:1 threshold and large text and controls
against 3:1. Decorative pairs are informational. A nonzero exit indicates a
failure. Inspect the foreground, background and theme together before changing a
shared token.

## Device checks

Verify the rendered interface on each platform. Check text scaling, focus order,
screen reader labels, right-to-left layouts, reduced motion, and keyboard navigation.
Exercise the [mobile scenarios](../qa/README.md) with screen lock, notification
previews, and permission changes. Use synthetic data for screenshots.
