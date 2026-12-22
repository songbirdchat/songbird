//! A chat's look and its timer: the theme picker (the themes past the first come
//! with Plus) and disappearing messages. The chat scene is in `scene.rs`.

use gpui_kit::{
    AnyElement, App, Context, Entity, FontWeight, Role, SharedString, Subscription, Window, div,
    prelude::*, px,
};
use songbird_design_tokens as dt;
use songbird_session::{ChatKind, CoreError, GroupInfo, PlanLevel};

use super::parts::{ask_line, timer_label};
use crate::core::model::{AppModel, core, model, run, send};
use crate::design::overlay;
use crate::design::{
    INSET_PLAIN, Icon, Tone, banner, c, footnote, group, icon, look, ring, row, text, toast,
    toggled, wash,
};

/// The theme picker: a sheet of swatches, each a small conversation in that theme.
struct Themes {
    chat: [u8; 16],
    model: Entity<AppModel>,
    _subscription: Subscription,
}

/// Opens the theme picker for `chat`.
pub fn open(chat: [u8; 16], window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| {
        let model = model(cx);
        let subscription = cx.observe(&model, |_, _, cx| cx.notify());
        Themes {
            chat,
            model,
            _subscription: subscription,
        }
    });
    overlay::sheet("Theme", view.into(), window, cx);
}

/// Sets `chat`'s theme; one that needs Plus opens the plans instead.
fn choose(chat: [u8; 16], theme: u8, needs_plus: bool, window: &mut Window, cx: &mut App) {
    if needs_plus {
        overlay::close_sheet(window, cx);
        toast::show("Chat themes come with Plus.", cx);
        crate::plans::open(window, cx);
        return;
    }
    if let Err(e) = core(cx).set_chat_theme(chat, theme) {
        toast::show(e.to_string(), cx);
    }
}

impl Render for Themes {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let (current, plus) = {
            let model = self.model.read(cx);
            (
                model
                    .chat(self.chat)
                    .map_or(0, |c| usize::from(c.state.theme)),
                model.plan.level == PlanLevel::Plus,
            )
        };
        let dark = l.mode == dt::Mode::Dark;
        let chat = self.chat;
        let bubble = self.model.read(cx).chat(chat).map_or(0, |c| c.state.bubble);
        let tiles = dt::CHAT_THEMES.iter().enumerate().map(|(i, theme)| {
            let (canvas, preset_bubble) = if dark {
                (theme.canvas.1, theme.bubble.1)
            } else {
                (theme.canvas.0, theme.bubble.0)
            };
            let chosen = current == i && bubble == 0;
            let needs_plus = i != 0 && !plus;
            let spoken = if needs_plus {
                format!("{}, comes with Plus", theme.name)
            } else {
                theme.name.to_owned()
            };
            let index = u8::try_from(i).unwrap_or(0);
            let mark = if chosen {
                Some(
                    div()
                        .absolute()
                        .top(px(4.))
                        .right(px(4.))
                        .size(px(18.))
                        .rounded_full()
                        .bg(c(l.p.primary))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(icon(Icon::Check, 12., l.p.primary_foreground)),
                )
            } else if needs_plus {
                Some(
                    div()
                        .absolute()
                        .top(px(4.))
                        .right(px(4.))
                        .size(px(18.))
                        .rounded_full()
                        .bg(c(l.p.card))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(icon(Icon::Lock, 11., l.p.muted_foreground)),
                )
            } else {
                None
            };
            div()
                .id(("chat-theme", i))
                .role(Role::RadioButton)
                .aria_label(SharedString::from(spoken))
                .aria_toggled(toggled(chosen))
                .aria_position_in_set(i + 1)
                .aria_size_of_set(dt::CHAT_THEMES.len())
                .focusable()
                .tab_stop(true)
                .cursor_pointer()
                .flex()
                .flex_col()
                .items_center()
                .gap_1()
                .rounded(px(l.r.card + 4.))
                .focus_visible(move |s| s.shadow(ring(l)))
                .on_click(move |_, window, cx| choose(chat, index, needs_plus, window, cx))
                .child(
                    // The ring sits 2pt outside the swatch: the chosen one reads by shape.
                    div()
                        .p(px(2.))
                        .rounded(px(l.r.card + 4.))
                        .border_2()
                        .border_color(if chosen {
                            c(l.p.primary)
                        } else {
                            wash(l.p.primary, 0.)
                        })
                        .child(
                            div()
                                .relative()
                                .w(px(72.))
                                .h(px(88.))
                                .rounded(px(l.r.card))
                                .bg(c(canvas))
                                .border_1()
                                .border_color(c(l.p.border))
                                .overflow_hidden()
                                .flex()
                                .flex_col()
                                .justify_center()
                                .gap(px(6.))
                                .p(px(8.))
                                .child(
                                    div()
                                        .h(px(12.))
                                        .w(px(34.))
                                        .rounded_full()
                                        .bg(c(l.p.bubble_in)),
                                )
                                .child(
                                    div().flex().justify_end().child(
                                        div()
                                            .h(px(12.))
                                            .w(px(42.))
                                            .rounded_full()
                                            .bg(c(preset_bubble)),
                                    ),
                                )
                                .children(mark),
                        ),
                )
                .child(
                    text(theme.name, dt::font::SMALL, 18., l.p.foreground).font_weight(if chosen {
                        FontWeight::SEMIBOLD
                    } else {
                        FontWeight::NORMAL
                    }),
                )
        });
        let swatches = dt::TINTS
            .iter()
            .flat_map(|&(name, day, _, deep)| {
                [(name.to_owned(), day), (format!("Deep {name}"), deep)]
            })
            .enumerate()
            .map(|(i, (name, fill))| {
                let at = u8::try_from(i + 1).unwrap_or_default();
                let chosen = bubble == at;
                div()
                    .id(("chat-bubble", i))
                    .role(Role::RadioButton)
                    .aria_label(SharedString::from(name))
                    .aria_toggled(toggled(chosen))
                    .focusable()
                    .tab_stop(true)
                    .cursor_pointer()
                    .size(px(42.))
                    .rounded_full()
                    .bg(c(fill))
                    .border_2()
                    .border_color(c(if chosen { l.p.foreground } else { l.p.card }))
                    .flex()
                    .items_center()
                    .justify_center()
                    .when(chosen, |el| {
                        el.child(icon(Icon::Check, 18., dt::Rgba(0xFFFF_FFFF)))
                    })
                    .on_click(move |_, window, cx| {
                        if !plus {
                            choose(chat, 0, true, window, cx);
                        } else if let Err(e) = core(cx).set_chat_bubble(chat, at) {
                            toast::show(e.to_string(), cx);
                        }
                    })
            });
        div()
            .flex()
            .flex_col()
            .gap_3()
            .pb_2()
            .child(footnote(
                "Only you see this. It tints this chat's background and your messages.",
                l,
            ))
            .when(!plus, |el| {
                el.child(div().px_4().child(banner(
                    Tone::Info,
                    Icon::Sparkles,
                    "Dusk is everyone's. The other themes come with Songbird Plus.",
                    l,
                )))
            })
            .child(
                div()
                    .id("chat-themes")
                    .role(Role::RadioGroup)
                    .aria_label("Chat theme")
                    .flex()
                    .flex_wrap()
                    .justify_center()
                    .gap_3()
                    .px_4()
                    .children(tiles),
            )
            .child(crate::design::section_title("Chat bubble", l))
            .child(
                div()
                    .flex()
                    .flex_wrap()
                    .justify_center()
                    .gap_2()
                    .px_4()
                    .children(swatches),
            )
            .child(
                div().px_4().child(
                    crate::design::button("reset-bubble", "Reset bubble color")
                        .ghost()
                        .disabled(bubble == 0)
                        .on_click(move |_, _, cx| {
                            if let Err(e) = core(cx).set_chat_bubble(chat, 0) {
                                toast::show(e.to_string(), cx);
                            }
                        }),
                ),
            )
    }
}

/// Disappearing messages: Off, 24 hours, 7 days, 4 weeks (the protocol's longest).
struct Timer {
    chat: [u8; 16],
    model: Entity<AppModel>,
    /// Why this account can't change it (a group whose admins keep it), once known.
    refused: Option<SharedString>,
    /// Whether the group's rules are read (a direct chat has none).
    ready: bool,
    group: bool,
    _subscription: Subscription,
}

/// Opens the disappearing-messages sheet for `chat`.
pub fn open_timer(chat: [u8; 16], window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| {
        let model = model(cx);
        let subscription = cx.observe(&model, |_, _, cx| cx.notify());
        let group = model
            .read(cx)
            .chat(chat)
            .is_some_and(|c| c.kind != ChatKind::Direct);
        if group {
            run(
                cx,
                move |core| async move { core.group_info(chat).await },
                |this: &mut Timer, info: Result<GroupInfo, CoreError>, cx| {
                    if let Ok(info) = info {
                        this.refused =
                            (!info.may_edit).then(|| ask_line(&info, "change this").into());
                        this.ready = true;
                        cx.notify();
                    }
                },
            );
        }
        Timer {
            chat,
            model,
            refused: None,
            ready: !group,
            group,
            _subscription: subscription,
        }
    });
    overlay::sheet("Disappearing messages", view.into(), window, cx);
}

impl Render for Timer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let current = self
            .model
            .read(cx)
            .chat(self.chat)
            .map_or(0, |c| c.timer_secs);
        let allowed = self.ready && self.refused.is_none();
        let chat = self.chat;
        let rows: Vec<AnyElement> = [0u32, 86_400, 604_800, 2_419_200]
            .into_iter()
            .enumerate()
            .map(|(i, secs)| {
                row(("chat-timer", i), timer_label(secs))
                    .radio(current == secs)
                    .disabled(!allowed)
                    .on_click(move |_, window, cx| {
                        overlay::close_sheet(window, cx);
                        send(
                            cx,
                            move |core| async move { core.set_timer(chat, secs).await },
                            |done, cx| {
                                if let Err(e) = done {
                                    toast::show(e.to_string(), cx);
                                }
                            },
                        );
                    })
                    .into_any_element()
            })
            .collect();
        div()
            .flex()
            .flex_col()
            .gap_3()
            .pb_2()
            .child(footnote(
                if self.group {
                    "New messages will disappear for everyone in the group after the time you choose. Messages already sent stay."
                } else {
                    "New messages in this chat will disappear after the time you choose. Anyone in the chat can still save or forward them before then."
                },
                l,
            ))
            .child(group(rows, INSET_PLAIN, l))
            .children(self.refused.clone().map(|why| footnote(why, l)))
    }
}
