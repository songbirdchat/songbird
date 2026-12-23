//! What floats over a window's content: menus, sheets and the system's confirmations (NSH's
//! `ui/chat_menu.rs`, `ui/controls.rs`). Each window has its own layer, so a menu opened in a
//! popped-out chat shows there. Escape, a press outside, or a choice closes whatever is open.

use std::collections::HashMap;
use std::rc::Rc;

use gpui_kit::{
    AnyView, AnyWindowHandle, App, AppContext as _, ClickEvent, Entity, FocusHandle, Global,
    KeyDownEvent, Pixels, Point, PromptLevel, Role, SharedString, Window, anchored, deferred, div,
    point, prelude::*, px,
};
use songbird_design_tokens as dt;

use super::button::icon_btn;
use super::icon::Icon;
use super::look::{c, look};
use super::parts::{icon, popup, text};

/// What a menu entry does when it is chosen.
type Run = Rc<dyn Fn(&mut Window, &mut App)>;

/// One entry of a menu.
#[derive(Clone)]
pub struct MenuItem {
    label: SharedString,
    glyph: Option<Icon>,
    danger: bool,
    checked: Option<bool>,
    hint: Option<SharedString>,
    rule_before: bool,
    disabled: bool,
    run: Run,
}

/// A menu entry `label`led that does `run`.
pub fn item(
    label: impl Into<SharedString>,
    run: impl Fn(&mut Window, &mut App) + 'static,
) -> MenuItem {
    MenuItem {
        label: label.into(),
        glyph: None,
        danger: false,
        checked: None,
        hint: None,
        rule_before: false,
        disabled: false,
        run: Rc::new(run),
    }
}

impl MenuItem {
    /// A glyph before the label.
    #[must_use]
    pub fn icon(mut self, glyph: Icon) -> Self {
        self.glyph = Some(glyph);
        self
    }

    /// Deleting or leaving.
    #[must_use]
    pub fn danger(mut self) -> Self {
        self.danger = true;
        self
    }

    /// A choice that is on or off: a check shows while on.
    #[must_use]
    pub fn checked(mut self, on: bool) -> Self {
        self.checked = Some(on);
        self
    }

    /// A trailing note (a shortcut, a value).
    #[must_use]
    pub fn hint(mut self, hint: impl Into<SharedString>) -> Self {
        self.hint = Some(hint.into());
        self
    }

    /// A rule above this entry.
    #[must_use]
    pub fn rule(mut self) -> Self {
        self.rule_before = true;
        self
    }

    /// Shown, but not available now.
    #[must_use]
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

/// A menu that is open.
struct Menu {
    at: Point<Pixels>,
    items: Vec<MenuItem>,
    min_w: f32,
    focus: FocusHandle,
    /// What had the keyboard before the menu opened: it gets it back when the menu closes.
    back: Option<FocusHandle>,
}

/// A sheet that is open: a centred panel over a scrim.
struct Sheet {
    title: SharedString,
    content: AnyView,
    width: f32,
    focus: FocusHandle,
    /// What had the keyboard before the sheet opened: it gets it back when the sheet closes.
    back: Option<FocusHandle>,
}

/// A popover that is open: a panel beside what opened it, without a scrim.
struct Popover {
    at: Point<Pixels>,
    content: AnyView,
    label: SharedString,
    focus: FocusHandle,
    /// What had the keyboard before the popover opened: it gets it back when it closes.
    back: Option<FocusHandle>,
}

/// What floats over one window.
#[derive(Default)]
pub struct Layer {
    menu: Option<Menu>,
    popover: Option<Popover>,
    sheet: Option<Sheet>,
}

#[derive(Default)]
struct Layers(HashMap<AnyWindowHandle, Entity<Layer>>);

impl Global for Layers {}

/// The layer of `window`, for its root to observe and draw.
pub fn state(window: &Window, cx: &mut App) -> Entity<Layer> {
    let handle = window.window_handle();
    if let Some(layer) = cx.default_global::<Layers>().0.get(&handle) {
        return layer.clone();
    }
    let layer = cx.new(|_| Layer::default());
    cx.default_global::<Layers>()
        .0
        .insert(handle, layer.clone());
    layer
}

/// Forgets a closed window's layer.
pub fn forget(window: &Window, cx: &mut App) {
    cx.default_global::<Layers>()
        .0
        .remove(&window.window_handle());
}

/// Opens a menu at `at` (a click's position), at least 220 points wide.
pub fn menu(at: Point<Pixels>, items: Vec<MenuItem>, window: &mut Window, cx: &mut App) {
    menu_wide(at, items, 220., window, cx);
}

/// Opens a menu at the place of the click that asked for it.
pub fn menu_at_click(event: &ClickEvent, items: Vec<MenuItem>, window: &mut Window, cx: &mut App) {
    menu(event.position() + point(px(0.), px(4.)), items, window, cx);
}

/// Opens a menu at `at`, at least `min_w` points wide.
pub fn menu_wide(
    at: Point<Pixels>,
    items: Vec<MenuItem>,
    min_w: f32,
    window: &mut Window,
    cx: &mut App,
) {
    let back = window.focused(cx);
    let focus = cx.focus_handle();
    window.focus(&focus, cx);
    state(window, cx).update(cx, |layer, cx| {
        let back = layer.menu.take().map_or(back, |open| open.back);
        layer.menu = Some(Menu {
            at,
            items,
            min_w,
            focus,
            back,
        });
        cx.notify();
    });
}

/// Opens a sheet titled `title` holding `content`: a centred panel 440 points wide.
pub fn sheet(title: impl Into<SharedString>, content: AnyView, window: &mut Window, cx: &mut App) {
    sheet_wide(title, content, 440., window, cx);
}

/// Opens a sheet `width` points wide.
pub fn sheet_wide(
    title: impl Into<SharedString>,
    content: AnyView,
    width: f32,
    window: &mut Window,
    cx: &mut App,
) {
    let back = window.focused(cx);
    let focus = cx.focus_handle();
    window.focus(&focus, cx);
    let title = title.into();
    state(window, cx).update(cx, |layer, cx| {
        // A sheet opened from a menu, or in place of another sheet, gives the keyboard back
        // to what had it before those.
        let back = match (layer.menu.take(), layer.popover.take(), layer.sheet.take()) {
            (_, _, Some(open)) => open.back,
            (_, Some(open), None) => open.back,
            (Some(open), None, None) => open.back,
            (None, None, None) => back,
        };
        layer.sheet = Some(Sheet {
            title,
            content,
            width,
            focus,
            back,
        });
        cx.notify();
    });
}

/// Opens a popover labelled `label` holding `content` at `at` (where the pointer pressed what
/// opened it), kept inside the window. A press outside or Esc closes it.
pub fn popover(
    at: Point<Pixels>,
    label: impl Into<SharedString>,
    content: AnyView,
    window: &mut Window,
    cx: &mut App,
) {
    let back = window.focused(cx);
    let focus = cx.focus_handle();
    window.focus(&focus, cx);
    let label = label.into();
    state(window, cx).update(cx, |layer, cx| {
        let back = match (layer.menu.take(), layer.popover.take()) {
            (_, Some(open)) => open.back,
            (Some(open), None) => open.back,
            (None, None) => back,
        };
        layer.popover = Some(Popover {
            at,
            content,
            label,
            focus,
            back,
        });
        cx.notify();
    });
}

/// Closes the window's popover (and any menu over it).
pub fn close_popover(window: &mut Window, cx: &mut App) {
    let closed = state(window, cx).update(cx, |layer, cx| {
        let open = layer.popover.take();
        if open.is_some() {
            layer.menu = None;
            cx.notify();
        }
        open.map(|p| (p.focus, p.back))
    });
    if let Some((focus, back)) = closed {
        give_back(&focus, back, window, cx);
    }
}

/// Closes the menu, or else the popover, or else the sheet. Answers whether anything was open.
pub fn dismiss(window: &mut Window, cx: &mut App) -> bool {
    let closed = state(window, cx).update(cx, |layer, cx| {
        let closed = match layer.menu.take() {
            Some(menu) => Some((menu.focus, menu.back)),
            None => match layer.popover.take() {
                Some(p) => Some((p.focus, p.back)),
                None => layer.sheet.take().map(|sheet| (sheet.focus, sheet.back)),
            },
        };
        if closed.is_some() {
            cx.notify();
        }
        closed
    });
    let Some((focus, back)) = closed else {
        return false;
    };
    give_back(&focus, back, window, cx);
    true
}

/// Restore sheet keyboard handling when a focused field is hidden.
pub fn focus_sheet(window: &mut Window, cx: &mut App) {
    if let Some(focus) = state(window, cx)
        .read(cx)
        .sheet
        .as_ref()
        .map(|s| s.focus.clone())
    {
        window.focus(&focus, cx);
    }
}

/// Closes the window's sheet (and any menu over it).
pub fn close_sheet(window: &mut Window, cx: &mut App) {
    let closed = state(window, cx).update(cx, |layer, cx| {
        let menu = layer.menu.take().map(|menu| (menu.focus, menu.back));
        let sheet = layer.sheet.take().map(|sheet| (sheet.focus, sheet.back));
        cx.notify();
        (menu, sheet)
    });
    match closed {
        (menu, Some((focus, back))) => {
            // A menu over the sheet counts as the sheet's.
            match menu.filter(|(menu, _)| menu.contains_focused(window, cx)) {
                Some((menu, _)) => give_back(&menu, back, window, cx),
                None => give_back(&focus, back, window, cx),
            }
        }
        (Some((focus, back)), None) => give_back(&focus, back, window, cx),
        (None, None) => {}
    }
}

/// Gives the keyboard back to what had it before the menu or sheet that `closed` held took
/// it, unless something else took it since.
fn give_back(closed: &FocusHandle, back: Option<FocusHandle>, window: &mut Window, cx: &mut App) {
    let Some(back) = back else { return };
    if window.focused(cx).is_none() || closed.contains_focused(window, cx) {
        window.focus(&back, cx);
    }
}

/// Whether a sheet or a menu is open in `window`.
pub fn is_open(window: &Window, cx: &mut App) -> bool {
    let layer = state(window, cx);
    let layer = layer.read(cx);
    layer.menu.is_some() || layer.popover.is_some() || layer.sheet.is_some()
}

/// Asks before something that can't be undone, in the system's own alert: Cancel and
/// `action`. `then` runs only on `action`.
pub fn confirm(
    title: &str,
    detail: &str,
    action: &str,
    window: &mut Window,
    cx: &mut App,
    then: impl FnOnce(&mut Window, &mut App) + 'static,
) {
    ask(
        PromptLevel::Warning,
        title,
        detail,
        action,
        window,
        cx,
        then,
    );
}

/// Asks before something that matters but can be undone, in the system's own alert.
pub fn ask_first(
    title: &str,
    detail: &str,
    action: &str,
    window: &mut Window,
    cx: &mut App,
    then: impl FnOnce(&mut Window, &mut App) + 'static,
) {
    ask(PromptLevel::Info, title, detail, action, window, cx, then);
}

fn ask(
    level: PromptLevel,
    title: &str,
    detail: &str,
    action: &str,
    window: &mut Window,
    cx: &mut App,
    then: impl FnOnce(&mut Window, &mut App) + 'static,
) {
    let answer = window.prompt(level, title, Some(detail), &[action, "Cancel"], cx);
    let handle = window.window_handle();
    cx.spawn(async move |cx| {
        if answer.await == Ok(0) {
            let _closed = handle.update(cx, |_, window, cx| then(window, cx));
        }
    })
    .detach();
}

/// Tells the person something they must see, in the system's own alert, with one button.
pub fn tell(title: &str, detail: &str, window: &mut Window, cx: &mut App) {
    let answer = window.prompt(PromptLevel::Info, title, Some(detail), &["OK"], cx);
    cx.spawn(async move |_| {
        let _answer = answer.await;
    })
    .detach();
}

/// Draws what floats over `window`: the sheet, then the menu over it.
pub fn layer(window: &mut Window, cx: &mut App) -> impl IntoElement + use<> {
    let l = look(window, cx);
    let state = state(window, cx);
    let layer = state.read(cx);
    let viewport = window.viewport_size();

    let sheet = layer.sheet.as_ref().map(|sheet| {
        let centred = l.m.centred_titles || l.skin == dt::Skin::Apple;
        div()
            .id("sheet-scrim")
            .absolute()
            .inset_0()
            .occlude()
            .bg(c(l.p.overlay))
            .flex()
            .items_center()
            .justify_center()
            .p_6()
            .on_click(|_, window, cx| close_sheet(window, cx))
            .child(
                popup(l, l.r.dialog)
                    .id("sheet")
                    .role(Role::Dialog)
                    .aria_label(sheet.title.clone())
                    .track_focus(&sheet.focus)
                    .on_key_down(|event: &KeyDownEvent, window, cx| {
                        if event.keystroke.key == "escape" {
                            close_sheet(window, cx);
                            cx.stop_propagation();
                        }
                    })
                    // A press on the panel is not a press on the scrim.
                    .on_click(|_, _, cx| cx.stop_propagation())
                    .w(px(sheet.width))
                    .max_w_full()
                    .max_h(viewport.height - px(48.))
                    .flex()
                    .flex_col()
                    .pt_2()
                    .pb_4()
                    .overflow_hidden()
                    .child(
                        div()
                            .flex()
                            .flex_none()
                            .items_center()
                            .pl_4()
                            .pr_2()
                            .pt_1()
                            .pb_2()
                            .when(centred, |el| el.child(div().w(px(32.))))
                            .child(
                                div()
                                    .id("sheet-title")
                                    .role(Role::Heading)
                                    .aria_level(1)
                                    .aria_label(sheet.title.clone())
                                    .flex_1()
                                    .when(centred, gpui_kit::Styled::text_center)
                                    .text_size(px(l.m.page_title.0))
                                    .font_weight(gpui_kit::FontWeight(l.m.page_title.1))
                                    .text_color(c(l.p.foreground))
                                    .child(sheet.title.clone()),
                            )
                            .child(
                                icon_btn("sheet-close", Icon::Close, "Close")
                                    .on_click(|_, window, cx| close_sheet(window, cx)),
                            ),
                    )
                    .child(
                        div()
                            .id("sheet-body")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .child(sheet.content.clone()),
                    ),
            )
    });

    let menu = layer.menu.as_ref().map(|menu| {
        let count = menu.items.len();
        let panel = popup(l, l.r.card)
            .id("menu")
            .role(Role::Menu)
            .track_focus(&menu.focus)
            .occlude()
            .min_w(px(menu.min_w))
            .p_1()
            .flex()
            .flex_col()
            .on_key_down(|event: &KeyDownEvent, window, cx| {
                match event.keystroke.key.as_str() {
                    "escape" => {
                        dismiss(window, cx);
                    }
                    "down" => window.focus_next(cx),
                    "up" => window.focus_prev(cx),
                    _ => return,
                }
                cx.stop_propagation();
            })
            .on_mouse_down_out(|_, window, cx| {
                dismiss(window, cx);
            })
            .children(menu.items.iter().enumerate().flat_map(|(i, entry)| {
                let ink = if entry.danger {
                    l.p.destructive
                } else {
                    l.p.foreground
                };
                let run = Rc::clone(&entry.run);
                let rule = entry.rule_before.then(|| {
                    div()
                        .h(px(1.))
                        .my_1()
                        .mx_3()
                        .bg(c(l.p.border))
                        .into_any_element()
                });
                let mut row = div()
                    .id(("menu-item", i))
                    .role(if entry.checked.is_some() {
                        Role::MenuItemCheckBox
                    } else {
                        Role::MenuItem
                    })
                    .aria_label(entry.label.clone())
                    .aria_position_in_set(i + 1)
                    .aria_size_of_set(count)
                    .min_h(px(34.))
                    .px_3()
                    .flex()
                    .items_center()
                    .gap_3()
                    .rounded(px(l.r.control));
                if let Some(on) = entry.checked {
                    row = row.aria_toggled(super::toggled(on));
                }
                if let Some(glyph) = entry.glyph {
                    row = row.child(icon(glyph, 18., ink));
                }
                row = row.child(
                    text(entry.label.clone(), dt::font::BODY_DESKTOP, 20., ink)
                        .flex_1()
                        .whitespace_nowrap(),
                );
                if entry.checked == Some(true) {
                    row = row.child(icon(Icon::Check, 16., l.p.primary));
                }
                if let Some(hint) = &entry.hint {
                    row = row.child(
                        text(hint.clone(), dt::font::SMALL, 18., l.p.muted_foreground)
                            .whitespace_nowrap(),
                    );
                }
                if entry.disabled {
                    row = row.opacity(0.45);
                } else {
                    row = row
                        .focusable()
                        .tab_stop(true)
                        .cursor_pointer()
                        .hover(move |s| s.bg(c(l.p.accent)))
                        .focus(move |s| s.bg(c(l.p.accent)))
                        .on_click(move |_, window, cx| {
                            dismiss(window, cx);
                            run(window, cx);
                        });
                }
                rule.into_iter()
                    .chain(std::iter::once(row.into_any_element()))
            }));
        deferred(
            anchored()
                .position(menu.at)
                .snap_to_window_with_margin(px(8.))
                .child(panel),
        )
        .with_priority(2)
    });

    let popover = layer.popover.as_ref().map(|p| {
        let panel = popup(l, l.r.card)
            .id("popover")
            .role(Role::Dialog)
            .aria_label(p.label.clone())
            .track_focus(&p.focus)
            .occlude()
            .on_key_down(|event: &KeyDownEvent, window, cx| {
                if event.keystroke.key == "escape" {
                    close_popover(window, cx);
                    cx.stop_propagation();
                }
            })
            .on_mouse_down_out(|_, window, cx| {
                // A press in a menu over the popover is the popover's own.
                if self::state(window, cx).read(cx).menu.is_none() {
                    close_popover(window, cx);
                }
            })
            .max_h(viewport.height - px(16.))
            .overflow_hidden()
            .py_2()
            .child(p.content.clone());
        deferred(
            anchored()
                .position(p.at)
                .snap_to_window_with_margin(px(8.))
                .child(panel),
        )
        .with_priority(1)
    });

    div()
        .absolute()
        .inset_0()
        .when(
            sheet.is_none() && menu.is_none() && popover.is_none(),
            |el| el.invisible(),
        )
        .children(sheet)
        .children(popover)
        .children(menu)
}
