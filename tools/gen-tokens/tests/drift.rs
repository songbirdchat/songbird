//! The drift test (`PHX-plan.md`, "The design system, once"): fails when any generated value
//! differs from today's app.
//!
//! - `theme.json` is unchanged since `beb237e` (its SHA-256, CO-1);
//! - each committed file is exactly what the generator writes from the sources now;
//! - each compiled Rust constant equals its source, with `theme.json` read again here by plain
//!   `serde_json` and merged here, independently of the generator's own reader;
//! - each Swift and Kotlin value equals its source, read back from the files;
//! - the values match the numbers the parity checklist records (CO-5 to CO-9), so a reader that
//!   silently read the wrong thing fails too;
//! - a changed source makes the committed files stale (the test catches drift, not only
//!   formatting).

#![allow(
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::many_single_char_names,
    reason = "test helpers fail the test loudly"
)]

use std::{fs, path::Path};

use serde_json::Value;
use songbird_design_tokens as dt;
use songbird_gen_tokens::{
    KOTLIN_OUT, RUST_OUT, SWIFT_OUT, THEME_SHA256, emit, generate, repo_root,
    source::{self, Source},
    theme_sha256,
};

type R = Result<(), Box<dyn std::error::Error>>;

fn src() -> Source {
    Source::read(&repo_root()).expect("today's sources read")
}

fn skin_of(name: &str) -> dt::Skin {
    match name {
        "Apple" => dt::Skin::Apple,
        "Material" => dt::Skin::Material,
        "Fluent" => dt::Skin::Fluent,
        "Adwaita" => dt::Skin::Adwaita,
        other => panic!("unknown skin {other}"),
    }
}

#[test]
fn theme_json_is_unchanged() -> R {
    assert_eq!(
        theme_sha256(&repo_root())?,
        THEME_SHA256,
        "apps/ui/theme.json changed: the colour scheme is the owner's (D-0190, CO-1)"
    );
    Ok(())
}

#[test]
fn committed_files_are_what_the_generator_writes() -> R {
    let root = repo_root();
    for (path, text) in generate(&root)? {
        let committed = fs::read_to_string(root.join(path))?;
        assert!(
            committed == text,
            "{path} differs from the sources: run `cargo run -p songbird-gen-tokens`"
        );
    }
    Ok(())
}

/// `theme.json` read with plain `serde_json` and merged here: base, then the skin's overrides,
/// then high contrast.
fn expected_palette(skin: &str, dark: bool, hc: bool) -> Vec<(String, u32)> {
    let text = fs::read_to_string(repo_root().join(source::THEME_JSON)).expect("theme.json");
    let v: Value = serde_json::from_str(&text).expect("valid JSON");
    let mode = if dark { "dark" } else { "light" };
    let base = v["cssVars"][mode].as_object().expect("a mode");
    let over = v["skins"][skin.to_lowercase()][mode].as_object();
    let s = src();
    let hc_over = if dark {
        &s.high_contrast_dark
    } else {
        &s.high_contrast_light
    };
    base.keys()
        .map(|k| {
            let mut value = base[k].as_str().expect("a string");
            if let Some(o) = over.and_then(|o| o.get(k)) {
                value = o.as_str().expect("a string");
            }
            let mut rgba = source::hex(value).expect("a colour");
            if hc && let Some((_, h)) = hc_over.iter().find(|(n, _)| n == k) {
                rgba = *h;
            }
            (k.clone(), rgba)
        })
        .collect()
}

#[test]
fn rust_palettes_equal_theme_json() {
    let s = src();
    assert_eq!(dt::TOKENS.len(), s.light.len());
    for skin in &s.skin_radii {
        for dark in [false, true] {
            for hc in [false, true] {
                let mode = if dark {
                    dt::Mode::Dark
                } else {
                    dt::Mode::Light
                };
                let p = dt::palette(skin_of(&skin.name), mode, hc);
                let want = expected_palette(&skin.name, dark, hc);
                assert_eq!(want.len(), dt::TOKENS.len());
                for (k, v) in want {
                    assert_eq!(
                        p.get(&k),
                        Some(dt::Rgba(v)),
                        "{} {mode:?} hc={hc} {k}",
                        skin.name
                    );
                }
            }
        }
    }
}

#[test]
fn rust_numbers_and_themes_equal_the_sources() {
    let s = src();
    for r in &s.skin_radii {
        let got = dt::radii(skin_of(&r.name));
        let got = [
            ("control", got.control),
            ("button", got.button),
            ("icon_button", got.icon_button),
            ("chip", got.chip),
            ("small", got.small),
            ("card", got.card),
            ("sheet", got.sheet),
            ("dialog", got.dialog),
            ("bubble", got.bubble),
            ("pane", got.pane),
            ("fab", got.fab),
            ("search", got.search),
        ];
        assert_eq!(r.radii.len(), got.len(), "{} has new radii", r.name);
        for (k, v) in &r.radii {
            let g = got.iter().find(|(n, _)| n == k).expect("a known radius").1;
            assert_eq!(g.to_bits(), v.to_bits(), "{} {k}", r.name);
        }
    }
    assert_eq!(dt::RADIUS_FULL.to_bits(), s.radius_full.to_bits());
    let base = [
        dt::base_radius::RADIUS,
        dt::base_radius::RADIUS_SM,
        dt::base_radius::RADIUS_LG,
        dt::base_radius::RADIUS_BUBBLE,
        dt::base_radius::RADIUS_SHEET,
    ];
    let want: Vec<f32> = s.base_radii.iter().map(|(_, v)| *v).collect();
    assert_eq!(want, base);
    let font = [
        dt::font::CAPTION,
        dt::font::SMALL,
        dt::font::BODY_DESKTOP,
        dt::font::BODY_MOBILE,
        dt::font::TITLE,
        dt::font::HEADING,
        dt::font::DISPLAY,
    ];
    assert_eq!(s.font.iter().map(|(_, v)| *v).collect::<Vec<_>>(), font);
    let motion = [
        dt::motion::INSTANT,
        dt::motion::FAST,
        dt::motion::BASE,
        dt::motion::SLOW,
        dt::motion::PRESS_SCALE,
        dt::motion::ICON_PRESS_SCALE,
    ];
    assert_eq!(s.motion.iter().map(|(_, v)| *v).collect::<Vec<_>>(), motion);
    let (a, b, c, d) = dt::motion::SETTLE;
    assert_eq!(s.settle, [a, b, c, d]);
    assert_eq!(dt::TOUCH.to_bits(), s.touch.to_bits());

    assert_eq!(dt::CHAT_THEMES.len(), s.chat_themes.len());
    for (g, w) in dt::CHAT_THEMES.iter().zip(&s.chat_themes) {
        assert_eq!(g.name, w.name);
        let pair = |p: (dt::Rgba, dt::Rgba)| (p.0.0, p.1.0);
        assert_eq!(pair(g.canvas), w.canvas, "{} canvas", w.name);
        assert_eq!(pair(g.bubble), w.bubble, "{} bubble", w.name);
        assert_eq!(pair(g.on_bubble), w.on_bubble, "{} on_bubble", w.name);
        assert_eq!(pair(g.soft), w.soft, "{} soft", w.name);
    }
    assert_eq!(dt::BUBBLE_QUIET.to_bits(), s.bubble_quiet.to_bits());
    assert_eq!(dt::BUBBLE_WASH.to_bits(), s.bubble_wash.to_bits());
    assert_eq!(
        dt::WALLPAPERS.iter().map(|w| w.name).collect::<Vec<_>>(),
        s.wallpapers
    );
    assert_eq!(
        dt::WALLPAPER_OPACITY.to_bits(),
        s.wallpaper_opacity.to_bits()
    );
}

/// The text between `start` and the first line after it that is exactly `end`.
fn block<'a>(text: &'a str, start: &str, end: &str) -> &'a str {
    let i = text
        .find(start)
        .unwrap_or_else(|| panic!("no `{start}` in the file"));
    let rest = &text[i..];
    let j = rest
        .find(&format!("\n{end}\n"))
        .unwrap_or_else(|| panic!("`{start}` never ends"));
    &rest[..j]
}

fn has_line(block: &str, line: &str, what: &str) {
    assert!(
        block.lines().any(|l| l.trim() == line),
        "{what}: expected `{line}`"
    );
}

#[test]
fn swift_values_equal_the_sources() -> R {
    let s = src();
    let text = fs::read_to_string(repo_root().join(SWIFT_OUT))?;
    for p in emit::palettes(&s) {
        let b = block(
            &text,
            &format!("static let {} = Palette(", p.camel()),
            "    )",
        );
        for (k, v) in expected_palette(&p.skin, p.dark, p.high_contrast) {
            // The last argument has no comma.
            let line = format!("{}: SBColor(0x{v:08X})", emit::camel(&k));
            assert!(
                b.lines()
                    .any(|l| l.trim() == line || l.trim() == format!("{line},")),
                "Swift {}: expected `{line}`",
                p.camel()
            );
        }
    }
    for r in &s.skin_radii {
        let b = block(
            &text,
            &format!("static let radii{} = Radii(", r.name),
            "    )",
        );
        for (k, v) in &r.radii {
            let line = format!("{}: {}", emit::camel(k), emit::float(*v));
            assert!(
                b.lines()
                    .any(|l| l.trim() == line || l.trim() == format!("{line},")),
                "Swift radii{}: expected `{line}`",
                r.name
            );
        }
    }
    let themes = block(&text, "static let chatThemes", "    ]");
    for t in &s.chat_themes {
        has_line(
            themes,
            &format!("name: \"{}\",", t.name),
            "Swift chat themes",
        );
        for (role, (l, d)) in [
            ("canvas", t.canvas),
            ("bubble", t.bubble),
            ("onBubble", t.on_bubble),
        ] {
            has_line(
                themes,
                &format!("{role}Light: SBColor(0x{l:08X}),"),
                &t.name,
            );
            has_line(themes, &format!("{role}Dark: SBColor(0x{d:08X}),"), &t.name);
        }
        has_line(
            themes,
            &format!("softLight: SBColor(0x{:08X}),", t.soft.0),
            &t.name,
        );
        has_line(
            themes,
            &format!("softDark: SBColor(0x{:08X})", t.soft.1),
            &t.name,
        );
    }
    for (k, v) in s.font.iter().chain(&s.motion) {
        let ty = if s.font.iter().any(|(n, _)| n == k) {
            "CGFloat"
        } else {
            "Double"
        };
        has_line(
            &text,
            &format!("static let {}: {ty} = {}", emit::camel(k), emit::float(*v)),
            "Swift type and motion",
        );
    }
    Ok(())
}

#[test]
fn kotlin_values_equal_the_sources() -> R {
    let s = src();
    let text = fs::read_to_string(repo_root().join(KOTLIN_OUT))?;
    for p in emit::palettes(&s) {
        let b = block(&text, &format!("val {} = Palette(", p.camel()), "    )");
        for (k, v) in expected_palette(&p.skin, p.dark, p.high_contrast) {
            // Compose's colour literal is ARGB.
            let argb = format!("0x{:08X}", v.rotate_right(8));
            has_line(
                b,
                &format!("{} = Color({argb}),", emit::camel(&k)),
                &format!("Kotlin {}", p.camel()),
            );
        }
    }
    for r in &s.skin_radii {
        let b = block(&text, &format!("val radii{} = Radii(", r.name), "    )");
        for (k, v) in &r.radii {
            has_line(
                b,
                &format!("{} = {}f,", emit::camel(k), emit::float(*v)),
                &format!("Kotlin radii{}", r.name),
            );
        }
    }
    let themes = block(&text, "val chatThemes", "    )");
    for t in &s.chat_themes {
        for (role, (l, d)) in [
            ("canvas", t.canvas),
            ("bubble", t.bubble),
            ("onBubble", t.on_bubble),
            ("soft", t.soft),
        ] {
            has_line(
                themes,
                &format!("{role}Light = Color({}),", emit::argb(l)),
                &t.name,
            );
            has_line(
                themes,
                &format!("{role}Dark = Color({}),", emit::argb(d)),
                &t.name,
            );
        }
    }
    for (k, v) in s.font.iter().chain(&s.motion) {
        has_line(
            &text,
            &format!("const val {k}: Float = {}f", emit::float(*v)),
            "Kotlin type and motion",
        );
    }
    Ok(())
}

/// The numbers `PHX-features.md` records, so a reader that read the wrong thing fails.
#[test]
fn values_match_the_parity_checklist() {
    // CO-1: the primary and its dark variant, a translucent overlay.
    assert_eq!(dt::APPLE_LIGHT.primary, dt::Rgba(0x4B3F_A8FF));
    assert_eq!(dt::APPLE_DARK.primary, dt::Rgba(0xA99C_F2FF));
    assert_eq!(dt::APPLE_LIGHT.overlay, dt::Rgba(0x0F0D_1A80));
    assert_eq!(dt::TOKENS.len(), 66, "66 tokens each (CO-1)");
    // CO-3: high contrast is applied last, over the skin.
    assert_eq!(
        dt::ADWAITA_DARK_HIGH_CONTRAST.background,
        dt::Rgba(0x0000_00FF)
    );
    assert_eq!(dt::MATERIAL_DARK.background, dt::Rgba(0x1413_18FF));
    // CO-4: the pane is the page, the canvas differs, in every skin and choice.
    for skin in dt::Skin::ALL {
        for mode in [dt::Mode::Light, dt::Mode::Dark] {
            for hc in [false, true] {
                let p = dt::palette(skin, mode, hc);
                assert_eq!(p.pane, p.background, "{skin:?} {mode:?} {hc}");
                assert_ne!(p.canvas, p.pane, "{skin:?} {mode:?} {hc}");
            }
        }
    }
    // CO-5: control / small / card / sheet / bubble / pane.
    let six = |r: &dt::Radii| [r.control, r.small, r.card, r.sheet, r.bubble, r.pane];
    assert_eq!(six(&dt::RADII_APPLE), [10.0, 7.0, 18.0, 28.0, 18.0, 16.0]);
    assert_eq!(six(&dt::RADII_MATERIAL), [4.0, 8.0, 20.0, 28.0, 20.0, 24.0]);
    assert_eq!(six(&dt::RADII_ADWAITA), [6.0, 6.0, 12.0, 14.0, 14.0, 12.0]);
    assert!((4.0..=8.0).contains(&dt::RADII_FLUENT.card), "Fluent 4–8");
    assert_eq!(dt::RADII_APPLE.button, dt::RADIUS_FULL, "capsule buttons");
    // CO-6, CO-7, CO-8.
    assert_eq!(
        [
            dt::font::CAPTION,
            dt::font::SMALL,
            dt::font::BODY_DESKTOP,
            dt::font::BODY_MOBILE,
            dt::font::TITLE,
            dt::font::HEADING,
            dt::font::DISPLAY
        ],
        [12.0, 13.0, 14.0, 16.0, 17.0, 20.0, 28.0]
    );
    assert_eq!(
        [
            dt::motion::INSTANT,
            dt::motion::FAST,
            dt::motion::BASE,
            dt::motion::SLOW,
            dt::motion::PRESS_SCALE,
            dt::motion::ICON_PRESS_SCALE
        ],
        [120.0, 180.0, 240.0, 360.0, 0.97, 0.94]
    );
    assert_eq!(dt::TOUCH, 48.0);
    // CO-9: seven chat themes in the picker's order, nine wallpapers.
    assert_eq!(
        dt::CHAT_THEMES.map(|t| t.name),
        ["Dusk", "Rose", "Sand", "Moss", "Sea", "Slate", "Night"]
    );
    assert_eq!(
        dt::CHAT_THEMES[0].bubble.0,
        dt::APPLE_LIGHT.primary,
        "Dusk is the brand violet"
    );
    // D-0249: NSH's nine tints in its order, named for the hue each shows.
    assert_eq!(
        dt::WALLPAPERS.map(|w| w.name),
        [
            "Default", "Sky", "Iris", "Rose", "Meadow", "Orchid", "Indigo", "Heather", "Lagoon"
        ]
    );
    assert_eq!(dt::WALLPAPERS[0].tint(&dt::APPLE_LIGHT), None);
    // Coral is avatar-1 at 22 %: 0x3A6A98 with alpha round(255 × 0.22) = 56.
    assert_eq!(
        dt::WALLPAPERS[1].tint(&dt::APPLE_LIGHT),
        Some(dt::Rgba(0x3A6A_9838))
    );
}

/// Copies the sources into a scratch tree, changes `file` with `edit`, and returns what the
/// generator writes from it.
fn generate_with(file: &str, edit: impl Fn(String) -> String) -> Vec<(&'static str, String)> {
    let dir = tempfile::tempdir().expect("a scratch dir");
    let root = repo_root();
    for p in source::ALL_SOURCES {
        let to = dir.path().join(p);
        fs::create_dir_all(to.parent().expect("a parent")).expect("dirs");
        let text = fs::read_to_string(root.join(p)).expect("a source");
        fs::write(&to, if p == file { edit(text) } else { text }).expect("written");
    }
    generate(Path::new(dir.path())).expect("generates").into()
}

fn stale(out: &[(&'static str, String)]) -> Vec<&'static str> {
    let root = repo_root();
    out.iter()
        .filter(|(p, text)| fs::read_to_string(root.join(p)).ok().as_deref() != Some(text.as_str()))
        .map(|(p, _)| *p)
        .collect()
}

#[test]
fn a_changed_source_makes_every_file_stale() {
    // A colour in theme.json (the header's SHA-256 changes too, but the value must as well).
    let out = generate_with(source::THEME_JSON, |t| t.replace("#4B3FA8", "#4B3FA9"));
    assert_eq!(stale(&out), [RUST_OUT, SWIFT_OUT, KOTLIN_OUT]);
    assert!(out.iter().all(|(_, t)| t.contains("4B3FA9")));
    // A high-contrast colour in theming.rs.
    let out = generate_with(source::THEMING_RS, |t| {
        t.replace("\"#362B8F\"", "\"#362B8E\"")
    });
    assert_eq!(stale(&out), [RUST_OUT, SWIFT_OUT, KOTLIN_OUT]);
    // A chat theme's bubble in chat/theme.rs.
    let out = generate_with(source::CHAT_THEME_RS, |t| t.replace("0xA33A5E", "0xA33A5F"));
    assert_eq!(stale(&out), [RUST_OUT, SWIFT_OUT, KOTLIN_OUT]);
    // A radius in skin.rs and a duration in tokens.rs.
    let out = generate_with(source::SKIN_RS, |t| {
        t.replacen("small: 7.0", "small: 7.5", 1)
    });
    assert_eq!(stale(&out), [RUST_OUT, SWIFT_OUT, KOTLIN_OUT]);
    let out = generate_with(source::TOKENS_RS, |t| {
        t.replace("SLOW: f32 = 360.0", "SLOW: f32 = 361.0")
    });
    assert_eq!(stale(&out), [RUST_OUT, SWIFT_OUT, KOTLIN_OUT]);
    // A wallpaper's tint.
    let out = generate_with(source::CHATS_RS, |t| {
        t.replace("opacity(0.22)", "opacity(0.23)")
    });
    assert_eq!(stale(&out), [RUST_OUT, SWIFT_OUT, KOTLIN_OUT]);
}
