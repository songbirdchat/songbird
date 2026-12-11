# Shared design assets

All three clients use the same palette, measurements, icons, and sounds.
The Rust files under `source/` are inputs to the generators. Edit these sources before regenerating platform files.

| Path | What | Read by |
| --- | --- | --- |
| `theme.json` | base radii, light and dark colours, the skins' surfaces (SHA-256 `cd1520…7d63`, pinned in `tools/gen-tokens`) | `tools/gen-tokens`, `docs/design/tools/contrast.py` |
| `source/theming.rs` | high contrast, light and dark | `tools/gen-tokens`, `contrast.py` |
| `source/ui/skin.rs`, `source/ui/tokens.rs` | each skin's radii; the type scale, motion, the touch target | `tools/gen-tokens` |
| `source/features/chat/theme.rs`, `source/store/model.rs` | the seven chat themes, their order, the bubble's strengths | `tools/gen-tokens` |
| `source/features/settings/chats.rs` | the nine wallpapers | `tools/gen-tokens` |
| `source/ui/icons.rs` | the in-app glyphs (Lucide shapes, ISC licence) | each app's `scripts/gen-icons.py` |
| `icon/` | the app icon and its Night, Paper and Lavender alternates: SVG masters, rendered PNGs, Android's adaptive icons in `icon/android/` | `scripts/render-icons.sh`; copies checked by `tools/gen-tokens/tests/icons.rs` |
| `sounds/` | the notification tones and ringtones, synthesized by `make_sounds.py` (deterministic) | copied into each app |

## Regenerating platform assets

```sh
cargo run --locked -p songbird-gen-tokens
python3 apps/ios-native/scripts/gen-icons.py
python3 apps/android-native/scripts/gen-icons.py
python3 apps/desktop/scripts/gen-icons.py
cargo test --locked -p songbird-gen-tokens
```

Review palette changes against the pinned theme digest. Run the
[interface checks](../docs/design/README.md) before committing generated files.
