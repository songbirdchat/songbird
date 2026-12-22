//! The main window (NSH's `lib.rs` and `shell.rs`): onboarding until a phone links this
//! device, then the floating panes on the canvas (the list with its destination bar, the
//! conversation, the info pane where it fits), and over them the palette,
//! the lock, the call, sheets and menus, and toasts.

use std::collections::HashMap;
use std::time::Duration;

use gpui_kit::{
    Animation, AnimationExt as _, AnyElement, AnyView, App, Context, Entity, FocusHandle,
    FontWeight, KeyDownEvent, Role, SharedString, Subscription, Window, WindowControlArea, div,
    prelude::*, px,
};
use songbird_design_tokens as dt;
use songbird_session::{Lifecycle, ThemeChoice};

use super::nav::{self, Nav, Tab};
use crate::core::model::{AppModel, core, model};
use crate::design::{
    self, GAP, INFO_W, Icon, LIST_W, Look, MARGIN, WIDE, avatar, c, empty_state, hint, icon, look,
    overlay, pane, ring, spinner, toast, unread_badge, wash,
};

/// The height of the band the macOS traffic lights sit in: the margin, the lights, the
/// margin again. The panes start right under it.
const TITLE_BAND: f32 = 40.;

/// The panes' top edge in `window`.
#[must_use]
pub fn pane_top(window: &Window) -> f32 {
    if cfg!(target_os = "macos") && !window.is_fullscreen() {
        TITLE_BAND
    } else {
        MARGIN
    }
}

/// Whether `window` is wide enough for panes side by side.
#[must_use]
pub fn is_wide(window: &Window) -> bool {
    f32::from(window.viewport_size().width) >= WIDE
}

/// The main window's content.
pub struct Root {
    model: Entity<AppModel>,
    nav: Entity<Nav>,
    focus: FocusHandle,
    onboarding: Option<AnyView>,
    lists: HashMap<Tab, AnyView>,
    conversation: Option<([u8; 16], AnyView)>,
    theme: (ThemeChoice, u8),
    /// The destination showing, and the one before it: the bar's mark slides between them.
    tab: (Tab, Tab),
    tab_moves: usize,
    _subscriptions: Vec<Subscription>,
}

impl Root {
    /// The content of the main window.
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let model = model(cx);
        let nav = nav::state(cx);
        let theme = (
            model.read(cx).settings.theme,
            model.read(cx).settings.app_tint,
        );
        design::look::apply(theme, window, cx);
        let toasts = toast::state(cx);
        let layer = overlay::state(window, cx);
        let subscriptions = vec![
            cx.observe_in(&model, window, |this, model, window, cx| {
                let theme = (
                    model.read(cx).settings.theme,
                    model.read(cx).settings.app_tint,
                );
                if theme != this.theme {
                    this.theme = theme;
                    design::look::apply(theme, window, cx);
                }
                // Another account's screens are never kept under this one.
                if model.read(cx).account.is_none() && !this.lists.is_empty() {
                    this.lists.clear();
                    this.conversation = None;
                }
                cx.notify();
            }),
            cx.observe(&nav, |this, nav, cx| {
                let tab = nav.read(cx).tab;
                if tab != this.tab.0 {
                    this.tab = (tab, this.tab.0);
                    this.tab_moves += 1;
                }
                cx.notify();
            }),
            cx.observe(&toasts, |_, _, cx| cx.notify()),
            cx.observe(&layer, |_, _, cx| cx.notify()),
            cx.observe_window_appearance(window, |this, window, cx| {
                design::look::apply(this.theme, window, cx);
                cx.notify();
            }),
            cx.observe_window_activation(window, |_, window, cx| {
                let active = window.is_window_active();
                core(cx).set_app_focused(active);
                crate::lock::window_active(active, window, cx);
                cx.notify();
            }),
            cx.observe_window_bounds(window, |_, _, cx| cx.notify()),
        ];
        core(cx).set_app_focused(window.is_window_active());
        crate::desktop::window_opened(window, cx);
        Self {
            model,
            nav,
            focus: cx.focus_handle(),
            onboarding: None,
            lists: HashMap::new(),
            conversation: None,
            theme,
            tab: (Tab::Chats, Tab::Chats),
            tab_moves: 0,
            _subscriptions: subscriptions,
        }
    }

    /// The view of destination `tab`'s list, made the first time it shows and kept, so each
    /// destination keeps its place.
    fn list(&mut self, tab: Tab, window: &mut Window, cx: &mut App) -> AnyView {
        if let Some(view) = self.lists.get(&tab) {
            return view.clone();
        }
        let view = match tab {
            Tab::Chats => crate::chats::list(window, cx),
            Tab::Calls => crate::calls::list(window, cx),
            Tab::Spaces => crate::spaces::list(window, cx),
            Tab::You => crate::you::list(window, cx),
        };
        self.lists.insert(tab, view.clone());
        view
    }

    /// The open chat's conversation, kept while it stays open (its scroll and draft survive
    /// a visit to another destination).
    fn conversation(&mut self, chat: [u8; 16], window: &mut Window, cx: &mut App) -> AnyView {
        match &self.conversation {
            Some((open, view)) if *open == chat => view.clone(),
            _ => {
                let view = crate::chat::conversation(chat, window, cx);
                self.conversation = Some((chat, view.clone()));
                view
            }
        }
    }

    /// The destination bar at the foot of the list pane: four items, one mark that slides
    /// under the chosen one.
    fn destinations(&self, l: Look, cx: &mut App) -> impl IntoElement + use<> {
        let (now, before) = self.tab;
        let unread = self.model.read(cx).total_unread();
        let me = self.model.read(cx).me();
        let name = self.model.read(cx).profile.name.clone();
        let reduced = !self.model.read(cx).settings.animations;
        let corner = match l.skin {
            dt::Skin::Fluent => 4.,
            dt::Skin::Adwaita => 6.,
            _ => dt::RADIUS_FULL,
        };
        let mark = div()
            .absolute()
            .top_0()
            .bottom_0()
            .w(gpui_kit::relative(0.25))
            .child(
                div()
                    .size_full()
                    .rounded(px(corner))
                    .bg(wash(
                        l.p.foreground,
                        match l.skin {
                            dt::Skin::Fluent => 0.06,
                            dt::Skin::Adwaita => 0.08,
                            _ => 0.07,
                        },
                    ))
                    .when(l.skin == dt::Skin::Fluent, |el| {
                        el.flex().flex_col().items_center().justify_end().child(
                            div()
                                .w(px(16.))
                                .h(px(3.))
                                .mb(px(2.))
                                .rounded_full()
                                .bg(c(l.p.primary)),
                        )
                    }),
            );
        #[allow(
            clippy::cast_precision_loss,
            reason = "a place among four destinations"
        )]
        let (from, to) = (before.index() as f32 * 0.25, now.index() as f32 * 0.25);
        let mark = if reduced || from == to {
            mark.left(gpui_kit::relative(to)).into_any_element()
        } else {
            mark.with_animation(
                ("destination-mark", self.tab_moves),
                Animation::new(Duration::from_millis(240)).with_easing(gpui_kit::ease_in_out),
                move |el, t| el.left(gpui_kit::relative(from + (to - from) * t)),
            )
            .into_any_element()
        };
        let items = Tab::ALL.map(|tab| {
            let chosen = tab == now;
            let ink = if chosen {
                l.p.foreground
            } else {
                l.p.muted_foreground
            };
            let glyph: AnyElement = match (tab, me) {
                (Tab::You, Some(me)) => avatar(me, &name, 20., l, cx).into_any_element(),
                (Tab::You, None) => icon(Icon::You, 20., ink).into_any_element(),
                (Tab::Chats, _) => icon(Icon::Chats, 20., ink).into_any_element(),
                (Tab::Calls, _) => icon(Icon::Calls, 20., ink).into_any_element(),
                (Tab::Spaces, _) => icon(Icon::Spaces, 20., ink).into_any_element(),
            };
            let spoken: SharedString = if tab == Tab::Chats && unread > 0 {
                format!("Chats, {unread} unread").into()
            } else {
                tab.label().into()
            };
            div()
                .id(("destination", tab.index()))
                .role(Role::Tab)
                .aria_label(spoken)
                .aria_selected(chosen)
                .aria_position_in_set(tab.index() + 1)
                .aria_size_of_set(Tab::ALL.len())
                .focusable()
                .tab_stop(true)
                .cursor_pointer()
                .relative()
                .flex_1()
                .h_full()
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(corner))
                .hover(move |s| s.bg(wash(l.p.foreground, 0.04)))
                .active(move |s| {
                    if l.skin == dt::Skin::Apple {
                        s.opacity(0.6)
                    } else {
                        s.bg(wash(l.p.foreground, 0.08))
                    }
                })
                .focus_visible(move |s| s.shadow(ring(l)))
                .tooltip(move |_, cx| hint(tab.label(), cx))
                .on_click(move |_, _, cx| nav::set_tab(tab, cx))
                .child(
                    div()
                        .relative()
                        .w(px(28.))
                        .h(px(24.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(glyph)
                        .when(tab == Tab::Chats && unread > 0, |el| {
                            el.child(
                                div()
                                    .absolute()
                                    .left(px(16.))
                                    .top(px(-10.))
                                    .rounded_full()
                                    .border_2()
                                    .border_color(c(l.p.pane))
                                    .child(unread_badge(unread, false, l)),
                            )
                        }),
                )
        });
        div()
            .flex_none()
            .p_2()
            .border_t_1()
            .border_color(c(l.p.border))
            .child(
                div()
                    .id("destinations")
                    .role(Role::TabList)
                    .aria_label("Destinations")
                    .relative()
                    .h(px(40.))
                    .flex()
                    .child(mark)
                    .children(items),
            )
    }

    /// What the conversation pane shows with nothing chosen.
    fn empty(tab: Tab, l: Look) -> AnyElement {
        let (glyph, heading, sentence) = match tab {
            Tab::Chats => (
                Icon::Lock,
                "Songbird for desktop",
                "Send and receive messages here, even when your phone is off. Your messages are end-to-end encrypted.",
            ),
            Tab::Calls => (
                Icon::Calls,
                "Calls",
                "Choose a call to see its details, or start one.",
            ),
            Tab::Spaces => (Icon::Spaces, "Spaces", "Choose a space or a channel."),
            Tab::You => (Icon::Settings, "Settings", "Choose a setting."),
        };
        empty_state(glyph, heading, sentence, None, l).into_any_element()
    }

    /// The app once linked: panes side by side in a wide window, one column in a narrow one.
    fn shell(&mut self, l: Look, window: &mut Window, cx: &mut App) -> AnyElement {
        let (tab, chat, top, info) = {
            let nav = self.nav.read(cx);
            (
                nav.tab,
                nav.chat,
                nav.stack.last().map(|p| p.view.clone()),
                nav.info.as_ref().map(|p| p.view.clone()),
            )
        };
        let width = f32::from(window.viewport_size().width);
        let wide = width >= WIDE;
        let info_beside = wide && design::info_fits(width);
        let list = self.list(tab, window, cx);
        let reduced = !self.model.read(cx).settings.animations;
        let list_content = div().flex_1().min_h_0().child(list);
        let list_content = if reduced {
            list_content.into_any_element()
        } else {
            // The destination chosen fades in; the one left goes at once.
            list_content
                .with_animation(
                    ("destination", self.tab_moves),
                    Animation::new(Duration::from_millis(180))
                        .with_easing(gpui_kit::ease_out_quint()),
                    |el, t| el.opacity(t),
                )
                .into_any_element()
        };
        let list_column = div()
            .flex()
            .flex_col()
            .size_full()
            .child(list_content)
            .child(self.destinations(l, cx));

        // Over the conversation: the page on top; else the info page where it has no pane of
        // its own; else the open chat; else the destination's empty state.
        let over = top.or_else(|| if info_beside { None } else { info.clone() });
        let detail: Option<AnyElement> = match (over, chat, tab) {
            (Some(page), _, _) => Some(page.into_any_element()),
            (None, Some(chat), Tab::Chats) => {
                Some(self.conversation(chat, window, cx).into_any_element())
            }
            (None, _, _) => None,
        };

        if !wide {
            // One column: the page, the chat, or the list.
            return div()
                .size_full()
                .pt(px(pane_top(window) - MARGIN))
                .bg(c(l.p.background))
                .child(match detail {
                    Some(detail) => div().size_full().child(detail),
                    None => list_column,
                })
                .into_any_element();
        }

        let mut row = div()
            .size_full()
            .flex()
            .gap(px(GAP))
            .pt(px(pane_top(window)))
            .px(px(MARGIN))
            .pb(px(MARGIN))
            .child(
                pane(l)
                    .id("list-pane")
                    .role(Role::Group)
                    .aria_label(tab.label())
                    .w(px(LIST_W))
                    .flex_none()
                    .h_full()
                    .child(list_column),
            )
            .child(
                pane(l)
                    .id("conversation-pane")
                    .role(Role::Group)
                    .aria_label("Conversation")
                    .flex_1()
                    .min_w_0()
                    .h_full()
                    .child(detail.unwrap_or_else(|| Self::empty(tab, l))),
            );
        if let (true, Some(info)) = (info_beside, info) {
            row = row.child(
                pane(l)
                    .id("info-pane")
                    .role(Role::Group)
                    .aria_label("Info")
                    .w(px(INFO_W))
                    .flex_none()
                    .h_full()
                    .child(info),
            );
        }
        row.into_any_element()
    }
}

/// The screen while the core opens the vault: the feather and a spinner.
fn starting(l: Look, reduced: bool) -> AnyElement {
    div()
        .size_full()
        .flex()
        .flex_col()
        .items_center()
        .justify_center()
        .gap_4()
        .child(icon(Icon::Feather, 48., l.p.primary))
        .child(spinner(20., l, reduced))
        .into_any_element()
}

impl Render for Root {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let (lifecycle, account, reduced) = {
            let m = self.model.read(cx);
            (
                m.lifecycle.clone(),
                m.account.is_some(),
                !m.settings.animations,
            )
        };
        // Just linked here, the flow keeps the window until its Continue.
        let linked = account && !(self.onboarding.is_some() && crate::onboarding::linking(cx));
        let locked = crate::lock::is_locked(cx);
        let content = match (&lifecycle, linked) {
            (Lifecycle::Starting | Lifecycle::Stopped, _) => starting(l, reduced),
            (Lifecycle::Failed(failure), _) => crate::onboarding::failed(failure, window, cx),
            (Lifecycle::Ready, false) => {
                let flow = match &self.onboarding {
                    Some(flow) => flow.clone(),
                    None => {
                        let flow = crate::onboarding::flow(window, cx);
                        self.onboarding = Some(flow.clone());
                        flow
                    }
                };
                div()
                    .size_full()
                    .pt(px(pane_top(window) - MARGIN))
                    .bg(c(l.p.background))
                    .child(flow)
                    .into_any_element()
            }
            (Lifecycle::Ready, true) => {
                self.onboarding = None;
                self.shell(l, window, cx)
            }
        };
        // A conversation's composer sits at the bottom: toasts clear it.
        let over_chat = linked && {
            let nav = self.nav.read(cx);
            nav.tab == Tab::Chats && nav.chat.is_some() && nav.stack.is_empty()
        };
        let toasts = toast::layer(if over_chat { 84. } else { 24. }, window, cx);
        let palette = if linked && !locked {
            crate::desktop::layer(window, cx)
        } else {
            None
        };
        let lock = crate::lock::layer(window, cx);
        let call = if linked {
            crate::calls::layer(window, cx)
        } else {
            None
        };
        let layers = overlay::layer(window, cx);
        // Escape goes back from a pushed page (or the info page over the conversation), as
        // Back does. A key reaches the root only through what is focused, so while something
        // covers the conversation and the keyboard is nowhere in the window (the control that
        // opened the page went with what it was on), the root takes it; once nothing covers
        // the conversation it gives it back, and the conversation takes the keys again.
        let covered =
            linked && nav::conversation_covered(f32::from(window.viewport_size().width), cx);
        if covered && !locked && !self.focus.contains_focused(window, cx) {
            window.focus(&self.focus, cx);
        } else if !covered && self.focus.is_focused(window) {
            window.blur(cx);
        }
        let mut root = div()
            .id("songbird")
            .track_focus(&self.focus)
            .on_key_down(move |event: &KeyDownEvent, window, cx| {
                let stroke = &event.keystroke;
                if linked
                    && !locked
                    && stroke.key == "escape"
                    && !stroke.modifiers.modified()
                    && nav::escape(f32::from(window.viewport_size().width), cx)
                {
                    cx.stop_propagation();
                }
            })
            .relative()
            .size_full()
            .bg(c(l.p.canvas))
            .text_size(px(dt::font::BODY_DESKTOP))
            .font_weight(FontWeight::NORMAL)
            .text_color(c(l.p.foreground));
        // While locked, nothing under the lock is drawn, so nothing of it reaches a screen
        // reader or a screen recording.
        if !(locked && linked) {
            root = root.child(content);
        }
        if cfg!(target_os = "macos") && !window.is_fullscreen() {
            // The band the traffic lights sit in drags the window.
            root = root.child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .right_0()
                    .h(px(pane_top(window) - 2.))
                    .window_control_area(WindowControlArea::Drag),
            );
        }
        root.children(palette)
            .children(lock)
            .children(call)
            .child(layers)
            .children(toasts)
            .children(crate::desktop::announcements(window, cx))
    }
}
