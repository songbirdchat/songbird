//! Reads the design tokens from `design/`, where they were copied byte for byte from the NSH
//! app at `a8fd6c6` when it was removed (D-0306):
//!
//! - `design/theme.json`: the base radii, the light and dark colours, and the skins' surface
//!   overrides (CO-1, CO-2);
//! - `design/source/theming.rs`: `HIGH_CONTRAST_LIGHT` and `HIGH_CONTRAST_DARK` (CO-3);
//! - `design/source/ui/skin.rs`: each skin's radii and `FULL` (CO-5);
//! - `design/source/ui/tokens.rs`: the type scale, motion and the touch target (CO-6 to CO-8);
//! - `design/source/features/chat/theme.rs` and `store/model.rs`: the seven chat themes, in the
//!   picker's order, and the bubble's quiet and wash strengths (CO-9);
//! - `design/source/features/settings/chats.rs`: the nine wallpapers (CO-9, SET-12).
//!
//! The Rust files are parsed with `syn`, never compiled or edited: they are the frozen NSH
//! sources (D-0190), kept whole so each value is still written in the one place it was.

use std::{fmt, fs, path::Path};

use anyhow::{Context, Result, anyhow, bail, ensure};
use serde::de::{Deserialize, Deserializer, MapAccess, Visitor};
use syn::{Expr, ExprCall, ExprLit, ExprStruct, ExprTuple, Item, Lit, Member, Pat};

/// One colour, `0xRRGGBBAA`.
pub type Rgba = u32;

/// A named list in the source's own order.
pub type Named<T> = Vec<(String, T)>;

/// A skin's surface overrides from `theme.json` `skins`.
#[derive(Debug, Clone, PartialEq)]
pub struct SkinColours {
    /// The skin's lower-case name (`material`).
    pub name: String,
    pub light: Named<Rgba>,
    pub dark: Named<Rgba>,
}

/// A skin's corner radii from `skin.rs`.
#[derive(Debug, Clone, PartialEq)]
pub struct SkinRadii {
    /// The skin's name as the app writes it (`Apple`).
    pub name: String,
    /// The `Radii` fields in declaration order (`control`, `button`, …), in points.
    pub radii: Named<f32>,
}

/// One chat theme from `chat/theme.rs`: (light, dark) for each role.
#[derive(Debug, Clone, PartialEq)]
pub struct ChatTheme {
    pub name: String,
    pub canvas: (Rgba, Rgba),
    pub bubble: (Rgba, Rgba),
    pub on_bubble: (Rgba, Rgba),
    pub soft: (Rgba, Rgba),
}

/// Every token, as today's app has it.
#[derive(Debug, Clone, PartialEq)]
pub struct Source {
    /// `cssVars.theme`: the base radii, in points.
    pub base_radii: Named<f32>,
    /// `cssVars.light` and `cssVars.dark`.
    pub light: Named<Rgba>,
    pub dark: Named<Rgba>,
    /// `skins.material`, `skins.fluent`, `skins.adwaita` (Apple keeps the base).
    pub skins: Vec<SkinColours>,
    /// The high-contrast overrides, applied last.
    pub high_contrast_light: Named<Rgba>,
    pub high_contrast_dark: Named<Rgba>,
    /// Every skin's radii, in `Skin::ALL`'s order as the consts are declared.
    pub skin_radii: Vec<SkinRadii>,
    /// The radius that makes a capsule (`FULL`).
    pub radius_full: f32,
    /// `font::*`, in points.
    pub font: Named<f32>,
    /// `motion::*` durations in milliseconds and press scales.
    pub motion: Named<f32>,
    /// `motion::SETTLE`, a cubic Bézier.
    pub settle: [f32; 4],
    /// `TOUCH`, in points.
    pub touch: f32,
    /// The chat themes, in the picker's order (`ChatTheme::ALL`).
    pub chat_themes: Vec<ChatTheme>,
    /// The bubble's quieter text and inner wash strengths (`QUIET`, `WASH`).
    pub bubble_quiet: f32,
    pub bubble_wash: f32,
    /// The wallpapers' names; wallpaper `i > 0` tints with `avatar-i`.
    pub wallpapers: Vec<String>,
    /// The tint's opacity over the chat background.
    pub wallpaper_opacity: f32,
}

/// The paths of the source files under the repository root.
pub const THEME_JSON: &str = "design/theme.json";
pub const THEMING_RS: &str = "design/source/theming.rs";
pub const SKIN_RS: &str = "design/source/ui/skin.rs";
pub const TOKENS_RS: &str = "design/source/ui/tokens.rs";
pub const CHAT_THEME_RS: &str = "design/source/features/chat/theme.rs";
pub const MODEL_RS: &str = "design/source/store/model.rs";
pub const CHATS_RS: &str = "design/source/features/settings/chats.rs";

/// Every source file, for change detection.
pub const ALL_SOURCES: [&str; 7] = [
    THEME_JSON,
    THEMING_RS,
    SKIN_RS,
    TOKENS_RS,
    CHAT_THEME_RS,
    MODEL_RS,
    CHATS_RS,
];

impl Source {
    /// Reads every source under `root` (the repository's root).
    pub fn read(root: &Path) -> Result<Source> {
        let read =
            |p: &str| fs::read_to_string(root.join(p)).with_context(|| format!("reading {p}"));
        let parse = |p: &str| -> Result<syn::File> {
            syn::parse_file(&read(p)?).with_context(|| format!("parsing {p}"))
        };

        let theme = parse_theme(&read(THEME_JSON)?)?;

        let theming = parse(THEMING_RS)?;
        let high_contrast_light = colour_pairs(const_expr(&theming.items, "HIGH_CONTRAST_LIGHT")?)?;
        let high_contrast_dark = colour_pairs(const_expr(&theming.items, "HIGH_CONTRAST_DARK")?)?;

        let skin = parse(SKIN_RS)?;
        let radius_full = float(const_expr(&skin.items, "FULL")?)?;
        let mut skin_radii = Vec::new();
        for item in &skin.items {
            if let Item::Const(c) = item
                && c.ty.to_token_stream_string() == "SkinSpec"
            {
                skin_radii.push(skin_spec_radii(&c.expr, radius_full)?);
            }
        }

        let tokens = parse(TOKENS_RS)?;
        let font_items = module_items(&tokens.items, "font")?;
        let font = float_consts(font_items)?;
        let motion_items = module_items(&tokens.items, "motion")?;
        let motion = float_consts(motion_items)?;
        let settle = float4(const_expr(motion_items, "SETTLE")?)?;
        let touch = float(const_expr(&tokens.items, "TOUCH")?)?;

        let model = parse(MODEL_RS)?;
        let order = chat_theme_order(&model.items)?;
        let chat = parse(CHAT_THEME_RS)?;
        let palettes = chat_palettes(&chat.items)?;
        let mut chat_themes = Vec::new();
        for name in &order {
            let theme = palettes
                .iter()
                .find(|t| &t.name == name)
                .ok_or_else(|| anyhow!("chat theme {name} has no palette"))?;
            chat_themes.push(theme.clone());
        }
        ensure!(
            chat_themes.len() == palettes.len(),
            "ChatTheme::ALL and palette() disagree"
        );
        let bubble_quiet = float(const_expr(&chat.items, "QUIET")?)?;
        let bubble_wash = float(const_expr(&chat.items, "WASH")?)?;

        let chats = parse(CHATS_RS)?;
        let count = int(const_expr(&chats.items, "WALLPAPERS")?)?;
        let wallpapers = hue_names(wallpaper_names(&chats.items)?);
        ensure!(
            u64::try_from(wallpapers.len())? == count,
            "WALLPAPERS is {count} but {} names",
            wallpapers.len()
        );
        let wallpaper_opacity = wallpaper_opacity(&chats.items)?;

        let source = Source {
            base_radii: theme.base_radii,
            light: theme.light,
            dark: theme.dark,
            skins: theme.skins,
            high_contrast_light,
            high_contrast_dark,
            skin_radii,
            radius_full,
            font,
            motion,
            settle,
            touch,
            chat_themes,
            bubble_quiet,
            bubble_wash,
            wallpapers,
            wallpaper_opacity,
        };
        source.check()?;
        Ok(source)
    }

    /// The invariants the generated code relies on.
    fn check(&self) -> Result<()> {
        let names = |v: &Named<Rgba>| v.iter().map(|(k, _)| k.clone()).collect::<Vec<_>>();
        ensure!(
            names(&self.light) == names(&self.dark),
            "light and dark list different tokens"
        );
        let known = names(&self.light);
        let overrides = self
            .skins
            .iter()
            .flat_map(|s| s.light.iter().chain(&s.dark))
            .chain(&self.high_contrast_light)
            .chain(&self.high_contrast_dark);
        for (k, _) in overrides {
            ensure!(known.contains(k), "an override names unknown token {k}");
        }
        ensure!(
            self.skin_radii.first().is_some_and(|s| s.name == "Apple"),
            "Apple comes first and keeps the base colours"
        );
        let fields = |s: &SkinRadii| s.radii.iter().map(|(k, _)| k.clone()).collect::<Vec<_>>();
        let first = self.skin_radii.first().map(fields).unwrap_or_default();
        for s in &self.skin_radii {
            ensure!(fields(s) == first, "{} lists different radii", s.name);
        }
        for s in &self.skins {
            ensure!(
                self.skin_radii
                    .iter()
                    .any(|r| r.name.to_lowercase() == s.name),
                "theme.json skin {} has no SkinSpec",
                s.name
            );
        }
        ensure!(
            self.wallpapers.len() <= 9,
            "wallpapers past 8 have no avatar hue"
        );
        Ok(())
    }

    /// The skin's colour overrides for `mode`, if it has any (Apple has none).
    fn skin_overrides(&self, skin: &str, dark: bool) -> &[(String, Rgba)] {
        self.skins
            .iter()
            .find(|s| s.name == skin.to_lowercase())
            .map_or(&[], |s| if dark { &s.dark } else { &s.light })
    }

    /// The full palette of `skin` in light or dark, with or without high contrast, merged as
    /// the app merges it (`theming::theme_json_for`): base, then the skin, then high contrast.
    #[must_use]
    pub fn resolve(&self, skin: &str, dark: bool, high_contrast: bool) -> Named<Rgba> {
        let mut out = if dark {
            self.dark.clone()
        } else {
            self.light.clone()
        };
        let mut apply = |over: &[(String, Rgba)]| {
            for (k, v) in over {
                if let Some(slot) = out.iter_mut().find(|(n, _)| n == k) {
                    slot.1 = *v;
                }
            }
        };
        apply(self.skin_overrides(skin, dark));
        if high_contrast {
            apply(if dark {
                &self.high_contrast_dark
            } else {
                &self.high_contrast_light
            });
        }
        out
    }
}

// ----------------------------------------------------------------- theme.json

struct Theme {
    base_radii: Named<f32>,
    light: Named<Rgba>,
    dark: Named<Rgba>,
    skins: Vec<SkinColours>,
}

/// A JSON value with object keys kept in the file's order (the workspace's `serde_json` has
/// no `preserve_order`, and turning it on would change every other crate's maps).
#[derive(Debug)]
enum Json {
    Str(String),
    Obj(Vec<(String, Json)>),
}

impl<'de> Deserialize<'de> for Json {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        struct V;
        impl<'de> Visitor<'de> for V {
            type Value = Json;
            fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
                f.write_str("a string or an object of them")
            }
            fn visit_str<E: serde::de::Error>(self, v: &str) -> Result<Json, E> {
                Ok(Json::Str(v.to_owned()))
            }
            fn visit_map<A: MapAccess<'de>>(self, mut m: A) -> Result<Json, A::Error> {
                let mut out = Vec::new();
                while let Some((k, v)) = m.next_entry::<String, Json>()? {
                    out.push((k, v));
                }
                Ok(Json::Obj(out))
            }
        }
        d.deserialize_any(V)
    }
}

impl Json {
    fn obj(&self, what: &str) -> Result<&[(String, Json)]> {
        match self {
            Json::Obj(o) => Ok(o),
            Json::Str(_) => bail!("{what} is not an object"),
        }
    }
    fn get(&self, key: &str) -> Result<&Json> {
        self.obj(key)?
            .iter()
            .find(|(k, _)| k == key)
            .map(|(_, v)| v)
            .ok_or_else(|| anyhow!("theme.json has no {key}"))
    }
    fn colours(&self, what: &str) -> Result<Named<Rgba>> {
        self.obj(what)?
            .iter()
            .map(|(k, v)| match v {
                Json::Str(s) => Ok((k.clone(), hex(s).with_context(|| format!("{what}.{k}"))?)),
                Json::Obj(_) => bail!("{what}.{k} is not a colour"),
            })
            .collect()
    }
}

fn parse_theme(text: &str) -> Result<Theme> {
    let root: Json = serde_json::from_str(text).context("theme.json")?;
    let vars = root.get("cssVars")?;
    let base_radii = vars
        .get("theme")?
        .obj("cssVars.theme")?
        .iter()
        .map(|(k, v)| match v {
            Json::Str(s) => {
                let n = s
                    .strip_suffix("px")
                    .ok_or_else(|| anyhow!("cssVars.theme.{k} is not in px"))?;
                Ok((k.clone(), n.parse::<f32>()?))
            }
            Json::Obj(_) => bail!("cssVars.theme.{k} is not a length"),
        })
        .collect::<Result<_>>()?;
    let light = vars.get("light")?.colours("cssVars.light")?;
    let dark = vars.get("dark")?.colours("cssVars.dark")?;
    let mut skins = Vec::new();
    for (name, skin) in root.get("skins")?.obj("skins")? {
        // `_comment` and any other note.
        if name.starts_with('_') {
            continue;
        }
        skins.push(SkinColours {
            name: name.clone(),
            light: skin.get("light")?.colours(&format!("skins.{name}.light"))?,
            dark: skin.get("dark")?.colours(&format!("skins.{name}.dark"))?,
        });
    }
    Ok(Theme {
        base_radii,
        light,
        dark,
        skins,
    })
}

/// `#RRGGBB` or `#RRGGBBAA` as `0xRRGGBBAA`.
pub fn hex(s: &str) -> Result<Rgba> {
    let h = s.strip_prefix('#').ok_or_else(|| anyhow!("{s} has no #"))?;
    ensure!(
        h.chars().all(|c| c.is_ascii_hexdigit()),
        "{s} is not hexadecimal"
    );
    match h.len() {
        6 => Ok((u32::from_str_radix(h, 16)? << 8) | 0xFF),
        8 => Ok(u32::from_str_radix(h, 16)?),
        _ => bail!("{s} is neither #RRGGBB nor #RRGGBBAA"),
    }
}

// ----------------------------------------------------------------- Rust sources

trait TypeString {
    fn to_token_stream_string(&self) -> String;
}

impl TypeString for syn::Type {
    fn to_token_stream_string(&self) -> String {
        match self {
            syn::Type::Path(p) => p
                .path
                .segments
                .iter()
                .map(|s| s.ident.to_string())
                .collect::<Vec<_>>()
                .join("::"),
            _ => String::new(),
        }
    }
}

/// The value of `const NAME` among `items`.
fn const_expr<'a>(items: &'a [Item], name: &str) -> Result<&'a Expr> {
    items
        .iter()
        .find_map(|i| match i {
            Item::Const(c) if c.ident == name => Some(&*c.expr),
            _ => None,
        })
        .ok_or_else(|| anyhow!("no const {name}"))
}

/// The items of the inline `mod name { … }`.
fn module_items<'a>(items: &'a [Item], name: &str) -> Result<&'a [Item]> {
    items
        .iter()
        .find_map(|i| match i {
            Item::Mod(m) if m.ident == name => m.content.as_ref().map(|(_, v)| v.as_slice()),
            _ => None,
        })
        .ok_or_else(|| anyhow!("no mod {name}"))
}

/// Every `const NAME: f32 = <float>;`, in order.
fn float_consts(items: &[Item]) -> Result<Named<f32>> {
    let mut out = Vec::new();
    for i in items {
        if let Item::Const(c) = i
            && c.ty.to_token_stream_string() == "f32"
        {
            out.push((c.ident.to_string(), float(&c.expr)?));
        }
    }
    ensure!(!out.is_empty(), "no f32 consts");
    Ok(out)
}

fn lit(e: &Expr) -> Result<&Lit> {
    match e {
        Expr::Lit(ExprLit { lit, .. }) => Ok(lit),
        Expr::Group(g) => lit(&g.expr),
        _ => bail!("not a literal"),
    }
}

fn float(e: &Expr) -> Result<f32> {
    match lit(e)? {
        Lit::Float(f) => Ok(f.base10_parse()?),
        Lit::Int(i) => Ok(i.base10_parse()?),
        _ => bail!("not a number"),
    }
}

fn int(e: &Expr) -> Result<u64> {
    match lit(e)? {
        Lit::Int(i) => Ok(i.base10_parse()?),
        _ => bail!("not an integer"),
    }
}

fn string(e: &Expr) -> Result<String> {
    match lit(e)? {
        Lit::Str(s) => Ok(s.value()),
        _ => bail!("not a string"),
    }
}

fn tuple(e: &Expr) -> Result<&ExprTuple> {
    match e {
        Expr::Tuple(t) => Ok(t),
        _ => bail!("not a tuple"),
    }
}

fn float4(e: &Expr) -> Result<[f32; 4]> {
    let t = tuple(e)?;
    let v = t.elems.iter().map(float).collect::<Result<Vec<_>>>()?;
    v.try_into()
        .map_err(|_| anyhow!("SETTLE is not four numbers"))
}

/// The elements of `&[…]` or `[…]`.
fn array(e: &Expr) -> Result<Vec<&Expr>> {
    match e {
        Expr::Reference(r) => array(&r.expr),
        Expr::Array(a) => Ok(a.elems.iter().collect()),
        _ => bail!("not an array"),
    }
}

/// `&[("name", "#RRGGBB"), …]`.
fn colour_pairs(e: &Expr) -> Result<Named<Rgba>> {
    array(e)?
        .into_iter()
        .map(|el| {
            let t = tuple(el)?;
            let mut it = t.elems.iter();
            let (Some(k), Some(v), None) = (it.next(), it.next(), it.next()) else {
                bail!("not a (name, colour) pair");
            };
            let name = string(k)?;
            let value = hex(&string(v)?).with_context(|| name.clone())?;
            Ok((name, value))
        })
        .collect()
}

fn field<'a>(s: &'a ExprStruct, name: &str) -> Result<&'a Expr> {
    s.fields
        .iter()
        .find(|f| matches!(&f.member, Member::Named(i) if i == name))
        .map(|f| &f.expr)
        .ok_or_else(|| anyhow!("no field {name}"))
}

fn last_ident(e: &Expr) -> Result<String> {
    match e {
        Expr::Path(p) => p
            .path
            .segments
            .last()
            .map(|s| s.ident.to_string())
            .ok_or_else(|| anyhow!("empty path")),
        _ => bail!("not a path"),
    }
}

/// `SkinSpec { skin: Skin::Apple, radius: Radii { control: 10.0, button: FULL, … }, … }`.
fn skin_spec_radii(e: &Expr, full: f32) -> Result<SkinRadii> {
    let Expr::Struct(spec) = e else {
        bail!("a SkinSpec const is not a struct literal");
    };
    let name = last_ident(field(spec, "skin")?)?;
    let Expr::Struct(radius) = field(spec, "radius")? else {
        bail!("{name}'s radius is not a struct literal");
    };
    let mut radii = Vec::new();
    for f in &radius.fields {
        let Member::Named(key) = &f.member else {
            bail!("unnamed radius");
        };
        let value = match &f.expr {
            Expr::Path(_) if last_ident(&f.expr)? == "FULL" => full,
            other => float(other).with_context(|| format!("{name}.radius.{key}"))?,
        };
        radii.push((key.to_string(), value));
    }
    Ok(SkinRadii { name, radii })
}

/// `ChatTheme::ALL`'s order.
fn chat_theme_order(items: &[Item]) -> Result<Vec<String>> {
    for i in items {
        if let Item::Impl(imp) = i
            && imp.self_ty.to_token_stream_string() == "ChatTheme"
        {
            for it in &imp.items {
                if let syn::ImplItem::Const(c) = it
                    && c.ident == "ALL"
                {
                    return array(&c.expr)?.into_iter().map(last_ident).collect();
                }
            }
        }
    }
    bail!("no ChatTheme::ALL")
}

/// The arms of `const fn palette(t: ChatTheme) -> Palette { … match t { … } }`.
fn chat_palettes(items: &[Item]) -> Result<Vec<ChatTheme>> {
    let palette = function(items, "palette")?;
    let matched = palette
        .block
        .stmts
        .iter()
        .find_map(|s| match s {
            syn::Stmt::Expr(Expr::Match(m), _) => Some(m),
            _ => None,
        })
        .ok_or_else(|| anyhow!("palette() has no match"))?;
    let pair = |e: &Expr| -> Result<(Rgba, Rgba)> {
        let t = tuple(e)?;
        let v = t
            .elems
            .iter()
            .map(|x| {
                let n = u32::try_from(int(x)?)?;
                ensure!(n <= 0x00FF_FFFF, "{n:#x} is not 0xRRGGBB");
                Ok((n << 8) | 0xFF)
            })
            .collect::<Result<Vec<_>>>()?;
        match v.as_slice() {
            [l, d] => Ok((*l, *d)),
            _ => bail!("not a (light, dark) pair"),
        }
    };
    let mut out = Vec::new();
    for arm in &matched.arms {
        let name = match &arm.pat {
            Pat::Path(p) => p
                .path
                .segments
                .last()
                .map(|s| s.ident.to_string())
                .ok_or_else(|| anyhow!("empty arm"))?,
            _ => bail!("a palette arm is not a theme"),
        };
        let Expr::Call(ExprCall { args, .. }) = &*arm.body else {
            bail!("{name}'s arm is not p(…)");
        };
        let a = args.iter().map(pair).collect::<Result<Vec<_>>>()?;
        let [canvas, bubble, on_bubble, soft] = a.as_slice() else {
            bail!("{name} has {} roles, not 4", a.len());
        };
        out.push(ChatTheme {
            name,
            canvas: *canvas,
            bubble: *bubble,
            on_bubble: *on_bubble,
            soft: *soft,
        });
    }
    Ok(out)
}

fn function<'a>(items: &'a [Item], name: &str) -> Result<&'a syn::ItemFn> {
    items
        .iter()
        .find_map(|i| match i {
            Item::Fn(f) if f.sig.ident == name => Some(f),
            _ => None,
        })
        .ok_or_else(|| anyhow!("no fn {name}"))
}

/// The names array indexed in `wallpaper_name`.
fn wallpaper_names(items: &[Item]) -> Result<Vec<String>> {
    let f = function(items, "wallpaper_name")?;
    let Some(syn::Stmt::Expr(Expr::Index(ix), _)) = f.block.stmts.last() else {
        bail!("wallpaper_name is not an indexed array");
    };
    array(&ix.expr)?.into_iter().map(string).collect()
}

/// The `.opacity(<float>)` in `wallpaper_tint`.
fn wallpaper_opacity(items: &[Item]) -> Result<f32> {
    use syn::visit::Visit;
    struct Find(Option<f32>, Option<anyhow::Error>);
    impl<'ast> Visit<'ast> for Find {
        fn visit_expr_method_call(&mut self, m: &'ast syn::ExprMethodCall) {
            if m.method == "opacity"
                && let Some(arg) = m.args.first()
            {
                match float(arg) {
                    Ok(v) if self.0.is_none() => self.0 = Some(v),
                    Ok(_) => self.1 = Some(anyhow!("wallpaper_tint has two opacities")),
                    Err(e) => self.1 = Some(e),
                }
            }
            syn::visit::visit_expr_method_call(self, m);
        }
    }
    let mut find = Find(None, None);
    find.visit_item_fn(function(items, "wallpaper_tint")?);
    if let Some(e) = find.1 {
        return Err(e);
    }
    find.0
        .ok_or_else(|| anyhow!("wallpaper_tint has no opacity"))
}

/// The names the native apps show for the wallpapers, one per avatar hue (D-0249). NSH named
/// them out of order with their tints (a blue "Coral", a purple "Amber"), so `VoiceOver` and
/// `TalkBack` read out the wrong colour; the tints and their order stay NSH's.
const HUE_NAMES: [&str; 9] = [
    "Default", "Sky", "Iris", "Rose", "Meadow", "Orchid", "Indigo", "Heather", "Lagoon",
];

/// NSH's nine wallpapers renamed for their hues; any other count is kept as NSH has it.
fn hue_names(names: Vec<String>) -> Vec<String> {
    if names.len() == HUE_NAMES.len() {
        HUE_NAMES.iter().map(|n| (*n).to_owned()).collect()
    } else {
        names
    }
}
