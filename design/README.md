# design/ — the one source of Songbird's look

The colours, type, spacing, radii, motion, glyphs, app icons and sounds of the three native apps
(`apps/ios-native`, `apps/android-native`, `apps/desktop`) come from here. They were copied byte
for byte from the NSH app (`apps/ui`) at `a8fd6c6`, when it was removed (D-0306), so the owner's
condition of D-0190 holds: the same colour scheme, the same icons, the same glyphs.

| Path | What | Read by |
| --- | --- | --- |
| `theme.json` | base radii, light and dark colours, the skins' surfaces (SHA-256 `cd1520…7d63`, pinned in `tools/gen-tokens`) | `tools/gen-tokens`, `docs/design/tools/contrast.py` |
| `source/theming.rs` | high contrast, light and dark | `tools/gen-tokens`, `contrast.py` |
| `source/ui/skin.rs`, `source/ui/tokens.rs` | each skin's radii; the type scale, motion, the touch target | `tools/gen-tokens` |
| `source/features/chat/theme.rs`, `source/store/model.rs` | the seven chat themes, their order, the bubble's strengths | `tools/gen-tokens` |
| `source/features/settings/chats.rs` | the nine wallpapers | `tools/gen-tokens` |
| `source/ui/icons.rs` | the in-app glyphs (Lucide shapes, ISC licence) | each app's `scripts/gen-icons.py` |
| `icon/` | the app icon and its Night, Paper and Lavender alternates (D-0179): SVG masters, rendered PNGs, Android's adaptive icons in `icon/android/` | `scripts/render-icons.sh`; copies checked by `tools/gen-tokens/tests/icons.rs` |
| `sounds/` | the notification tones and ringtones, synthesized by `make_sounds.py` (deterministic) | copied into each app |
| `DESIGN.md` | the NSH design system's rationale | people |

The `.rs` files under `source/` are data, not code: they are never compiled, only parsed with
`syn` (tokens) or read line by line (glyphs), and kept whole so every value stays written in the
one place it was. Don't edit them. A changed colour is the owner's decision (D-0190, CO-1), and
`tools/gen-tokens/tests/drift.rs` fails until it is made on purpose.

After a change here:

```bash
cargo run -p songbird-gen-tokens
```

```bash
python3 apps/ios-native/scripts/gen-icons.py
```

```bash
python3 apps/android-native/scripts/gen-icons.py
```

```bash
python3 apps/desktop/scripts/gen-icons.py
```

and commit what they write.
