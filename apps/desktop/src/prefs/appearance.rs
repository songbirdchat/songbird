//! Appearance: the theme, which changes the window's palette at once (the shell
//! applies the setting through `design::look`); the app icon, the main one for everyone and
//! the others with Plus (the Dock's icon on macOS and the taskbar's on Windows
//! while Songbird runs; Linux has none an app may change, so it isn't offered there); and
//! less motion.

use std::sync::Arc;

use gpui_kit::{
    AnyView, App, Context, Entity, Global, Image, ImageFormat, ObjectFit, Role, SharedString,
    Subscription, Window, div, img, prelude::*, px,
};
use songbird_design_tokens as dt;
use songbird_session::{PlanLevel, ThemeChoice};

use super::parts::{change, column, radio_row, settings, switch_row};
use crate::core::model::model;
use crate::design::{
    INSET_PLAIN, INSET_TILE, Icon, c, card, footnote, group, icon, look, ring, section_title, tag,
    text, toast,
};
use crate::shell::page::page as frame;

/// The icons, in the setting's order; the first is the main one.
const ICONS: [(&str, &[u8]); 15] = [
    (
        "Songbird",
        include_bytes!("../../assets/icon/songbird-512.png"),
    ),
    ("Night", include_bytes!("../../assets/icon/night-512.png")),
    ("Paper", include_bytes!("../../assets/icon/paper-512.png")),
    (
        "Lavender",
        include_bytes!("../../assets/icon/lavender-512.png"),
    ),
    ("Aurora", include_bytes!("../../assets/icon/aurora-512.png")),
    ("Ember", include_bytes!("../../assets/icon/ember-512.png")),
    (
        "Glacier",
        include_bytes!("../../assets/icon/glacier-512.png"),
    ),
    ("Bloom", include_bytes!("../../assets/icon/bloom-512.png")),
    ("Lagoon", include_bytes!("../../assets/icon/lagoon-512.png")),
    ("Iris", include_bytes!("../../assets/icon/iris-512.png")),
    ("Honey", include_bytes!("../../assets/icon/honey-512.png")),
    ("Mint", include_bytes!("../../assets/icon/mint-512.png")),
    ("Sky", include_bytes!("../../assets/icon/sky-512.png")),
    ("Blush", include_bytes!("../../assets/icon/blush-512.png")),
    (
        "Graphite",
        include_bytes!("../../assets/icon/graphite-512.png"),
    ),
];

const THEMES: [(ThemeChoice, &str, &str); 4] = [
    (
        ThemeChoice::System,
        "System",
        "Follows your computer's light or dark setting.",
    ),
    (
        ThemeChoice::Light,
        "Light",
        "Always light, whatever your computer uses.",
    ),
    (
        ThemeChoice::Dark,
        "Dark",
        "Always dark, easier on the eyes at night.",
    ),
    (
        ThemeChoice::HighContrast,
        "High contrast",
        "Stronger text, borders and colours, in light or dark.",
    ),
];

/// The icon the system shows now. A desktop starts with its bundle's icon, so the chosen one
/// is set again at every start, and the main one comes back while the account has no Plus.
struct AppIcon {
    shown: u8,
    _model: Subscription,
}

struct Shared(Entity<AppIcon>);

impl Global for Shared {}

/// Starts keeping the app's icon in step with the setting and the plan. Call once, at
/// start-up, after the core is installed.
pub(super) fn install(cx: &mut App) {
    if !songbird_device::icon::supported() {
        return;
    }
    let state = cx.new(|cx| {
        let model = model(cx);
        let subscription = cx.observe(&model, |this: &mut AppIcon, _, cx| this.follow(cx));
        let mut this = AppIcon {
            shown: 0,
            _model: subscription,
        };
        this.follow(cx);
        this
    });
    cx.set_global(Shared(state));
}

/// The icon the account may show: the chosen one with Plus, else the main one.
fn wanted(cx: &App) -> u8 {
    let model = model(cx);
    let model = model.read(cx);
    if model.plan.level == PlanLevel::Plus {
        model.settings.app_icon.min(14)
    } else {
        0
    }
}

impl AppIcon {
    fn follow(&mut self, cx: &mut Context<Self>) {
        let want = wanted(cx);
        if want != self.shown {
            drop(self.show(want));
        }
    }

    /// Asks the system to show icon `i`; the answer says whether it did.
    fn show(&mut self, i: u8) -> tokio::sync::oneshot::Receiver<bool> {
        let (tx, rx) = tokio::sync::oneshot::channel();
        let at = usize::from(i).min(ICONS.len() - 1);
        let (name, png) = ICONS.get(at).copied().unwrap_or(ICONS[0]);
        self.shown = i;
        songbird_device::icon::set(
            (at > 0).then_some(name),
            png,
            Box::new(move |ok| {
                if !ok {
                    log::warn!("the system didn't change the app's icon");
                }
                // Nobody waits any more when the page that asked has gone.
                let _gone = tx.send(ok);
            }),
        );
        rx
    }
}

/// The Appearance page.
struct Appearance {
    pictures: Vec<Arc<Image>>,
    changing: bool,
    _model: Subscription,
}

pub(super) fn page(cx: &mut App) -> AnyView {
    cx.new(|cx| Appearance {
        pictures: ICONS
            .iter()
            .map(|(_, png)| Arc::new(Image::from_bytes(ImageFormat::Png, png.to_vec())))
            .collect(),
        changing: false,
        _model: cx.observe(&model(cx), |_, _, cx| cx.notify()),
    })
    .into()
}

impl Appearance {
    fn choose(&mut self, i: u8, window: &mut Window, cx: &mut Context<Self>) {
        let plus = model(cx).read(cx).plan.level == PlanLevel::Plus;
        if i > 0 && !plus {
            toast::show("App icons come with Songbird Plus", cx);
            crate::plans::open(window, cx);
            return;
        }
        if self.changing || settings(cx).app_icon == i {
            return;
        }
        let Some(state) = cx.try_global::<Shared>().map(|s| s.0.clone()) else {
            return;
        };
        self.changing = true;
        let answer = state.update(cx, |state, _| state.show(i));
        cx.spawn(async move |this, cx| {
            let ok = answer.await.unwrap_or(false);
            let _gone = this.update(cx, |this, cx| {
                this.changing = false;
                if ok {
                    change(cx, move |s| s.app_icon = i);
                } else {
                    toast::show(
                        "Your computer didn't change Songbird's icon. Try again.",
                        cx,
                    );
                }
                cx.notify();
            });
        })
        .detach();
    }
}

impl Render for Appearance {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let s = settings(cx);
        let plus = model(cx).read(cx).plan.level == PlanLevel::Plus;
        let mut body = column().child(section_title("Theme", l)).child(group(
            THEMES.iter().enumerate().map(|(i, (choice, title, line))| {
                let choice = *choice;
                radio_row(("theme", i), *title, line, s.theme == choice, move |s| {
                    s.theme = choice
                })
            }),
            INSET_PLAIN,
            l,
        ));

        let swatches = dt::TINTS
            .iter()
            .enumerate()
            .map(|(i, &(name, day, night, _))| {
                let at = u8::try_from(i + 1).unwrap_or_default();
                let chosen = s.app_tint == at;
                let dark = l.mode == dt::Mode::Dark;
                div()
                    .id(("app-tint", i))
                    .role(Role::RadioButton)
                    .aria_label(name)
                    .aria_toggled(crate::design::toggled(chosen))
                    .focusable()
                    .tab_stop(true)
                    .cursor_pointer()
                    .rounded_full()
                    .size(px(44.))
                    .border_2()
                    .border_color(c(if chosen { l.p.foreground } else { l.p.card }))
                    .bg(c(if dark { night } else { day }))
                    .flex()
                    .items_center()
                    .justify_center()
                    .when(chosen, |el| {
                        el.child(icon(Icon::Check, 18., l.p.primary_foreground))
                    })
                    .on_click(move |_, _, cx| change(cx, move |s| s.app_tint = at))
            });
        body = body
            .child(section_title("App color", l))
            .child(
                div()
                    .px_4()
                    .child(card(l).p_3().flex().flex_wrap().gap_3().children(swatches)),
            )
            .child(
                div().px_4().child(
                    crate::design::button("reset-tint", "Reset app color")
                        .ghost()
                        .disabled(s.app_tint == 0)
                        .on_click(|_, _, cx| change(cx, |s| s.app_tint = 0)),
                ),
            );
        if songbird_device::icon::supported() {
            let current = if plus { s.app_icon.min(14) } else { 0 };
            let count = ICONS.len();
            let tiles = ICONS.iter().enumerate().map(|(i, (name, _))| {
                let at = u8::try_from(i).unwrap_or(0);
                let chosen = at == current;
                let locked = i > 0 && !plus;
                let spoken: SharedString = if locked {
                    format!("{name} app icon, with Songbird Plus").into()
                } else {
                    format!("{name} app icon").into()
                };
                let mut picture = div()
                    .relative()
                    .p(px(3.))
                    .rounded(px(16.))
                    .border_2()
                    .border_color(c(if chosen { l.p.primary } else { l.p.card }))
                    .child(
                        div()
                            .size(px(56.))
                            .rounded(px(13.))
                            .overflow_hidden()
                            .border_1()
                            .border_color(c(l.p.border))
                            .children(self.pictures.get(i).cloned().map(|picture| {
                                img(picture).size_full().object_fit(ObjectFit::Cover)
                            })),
                    );
                if locked {
                    // A lock on the icons Plus unlocks: not colour alone.
                    picture = picture.child(
                        div()
                            .absolute()
                            .right(px(-4.))
                            .bottom(px(-4.))
                            .size(px(22.))
                            .rounded_full()
                            .flex()
                            .items_center()
                            .justify_center()
                            .bg(c(l.p.card))
                            .border_1()
                            .border_color(c(l.p.border))
                            .child(icon(Icon::Lock, 11., l.p.muted_foreground)),
                    );
                }
                div()
                    .id(("app-icon", i))
                    .role(Role::ListBoxOption)
                    .aria_label(spoken)
                    .aria_selected(chosen)
                    .aria_position_in_set(i + 1)
                    .aria_size_of_set(count)
                    .focusable()
                    .tab_stop(true)
                    .cursor_pointer()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap(px(6.))
                    .p_1()
                    .rounded(px(l.r.control))
                    .hover(|s| s.opacity(0.85))
                    .focus_visible(move |s| s.shadow(ring(l)))
                    .on_click(cx.listener(move |this, _, window, cx| this.choose(at, window, cx)))
                    .child(picture)
                    .child(text(
                        *name,
                        dt::font::CAPTION,
                        16.,
                        if chosen {
                            l.p.foreground
                        } else {
                            l.p.muted_foreground
                        },
                    ))
            });
            let note = if !plus {
                "Choose another icon with Songbird Plus."
            } else if cfg!(target_os = "macos") {
                "Shows in the Dock while Songbird is open."
            } else {
                "Shows on the taskbar while Songbird is open."
            };
            body = body
                .child(
                    div()
                        .flex()
                        .items_end()
                        .child(section_title("App icon", l).pr_2())
                        .when(!plus, |el| el.child(div().pb_2().child(tag("Plus", l)))),
                )
                .child(
                    div().px_4().child(
                        card(l)
                            .p_3()
                            .id("app-icons")
                            .role(Role::ListBox)
                            .aria_label("App icon")
                            .flex()
                            .flex_wrap()
                            .gap_3()
                            .children(tiles),
                    ),
                )
                .child(footnote(note, l));
        }

        body = body.child(section_title("Display", l)).child(group(
            [switch_row(
                "appearance-motion",
                "Reduce motion",
                "Songbird keeps movement to fades: nothing slides, shakes or spins.",
                Some(Icon::Zap),
                !s.animations,
                |s, on| s.animations = !on,
            )],
            INSET_TILE,
            l,
        ));
        frame("appearance", "Appearance", Vec::new(), body, window, cx)
    }
}
