//! The Desktop settings page (DT-8) and the keyboard shortcuts' cheat sheet (DT-3), NSH's.

use gpui_kit::{
    AnyElement, App, AppContext as _, Context, FocusHandle, KeyDownEvent, Role, SharedString,
    Window, div, prelude::*, px,
};
use songbird_design_tokens as dt;

use super::keys::{Group, SHORTCUTS};
use super::login::{self, Status};
use super::{notify, shell, tray};
use crate::design::parts::Spoken as _;
use crate::design::{
    INSET_PLAIN, INSET_TILE, Icon, Look, button, c, footnote, group, key_caps, look, muted, row,
    section_title, text, toast,
};
use crate::shell::nav::{self, Tab};
use crate::shell::page::page;

const DESKTOP_KEY: &str = "desktop-settings";
const SHORTCUTS_KEY: &str = "shortcuts";

/// Escape on a page goes back, as Back does.
fn escape_pops(event: &KeyDownEvent, _: &mut Window, cx: &mut App) {
    if event.keystroke.key == "escape" && !event.keystroke.modifiers.modified() {
        nav::pop(cx);
        cx.stop_propagation();
    }
}

// ---- Desktop -----------------------------------------------------------------------------

/// The Desktop settings page.
struct DesktopSettings {
    login: Status,
    focus: FocusHandle,
}

/// Opens the Desktop settings page beside the You list.
pub fn open(window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| DesktopSettings { login: login::status(), focus: cx.focus_handle() });
    let focus = view.read(cx).focus.clone();
    nav::set_tab(Tab::You, cx);
    nav::show(DESKTOP_KEY, view, cx);
    window.focus(&focus, cx);
}

impl DesktopSettings {
    fn set_login(&mut self, on: bool, cx: &mut Context<Self>) {
        match login::set(on) {
            Ok(status) => {
                if status == Status::NeedsApproval {
                    toast::show("Allow Songbird in Login Items to finish", cx);
                }
                self.login = status;
            }
            Err(why) => {
                log::warn!("the login item: {why}");
                toast::show(
                    if on {
                        "Songbird could not be set to open at login"
                    } else {
                        "Songbird could not be removed from login items"
                    },
                    cx,
                );
                self.login = login::status();
            }
        }
        cx.notify();
    }
}

impl Render for DesktopSettings {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let login_on = self.login.is_on();
        let unavailable = match &self.login {
            Status::Unavailable(why) => Some(why.clone()),
            _ => None,
        };
        let mut startup = row("desktop-login", "Open at login")
            .subtitle("Songbird starts quietly in the background when you sign in.")
            .switch(login_on)
            .disabled(unavailable.is_some());
        if unavailable.is_none() {
            startup = startup.on_click(cx.listener(move |this, _, _, cx| this.set_login(!login_on, cx)));
        }
        let mut body = div()
            .flex()
            .flex_col()
            .child(section_title("Startup", l))
            .child(group([startup.into_any_element()], INSET_PLAIN, l));
        if let Some(why) = unavailable {
            body = body.child(footnote(why, l));
        }
        if self.login == Status::NeedsApproval {
            body = body
                .child(footnote(
                    "Waiting for you to allow Songbird in System Settings, under Login Items.",
                    l,
                ))
                .child(
                    div().mx_4().mt_2().flex().child(
                        button("desktop-login-items", "Open Login Items")
                            .outline()
                            .small()
                            .on_click(|_, _, _| login::open_system_settings()),
                    ),
                );
        }
        if tray::OFFERED {
            let on = shell::prefs(cx).tray;
            // Linux has no switch: see `tray::OFFERED`.
            let (title, switch, subtitle) = if cfg!(target_os = "macos") {
                (
                    "Menu bar",
                    "Show in menu bar",
                    "The feather shows your unread count. Closing the window keeps Songbird running there, so messages and calls still notify you.",
                )
            } else {
                (
                    "System tray",
                    "Show in system tray",
                    "Point at Songbird's icon to see your unread count. Closing the window keeps Songbird running there, so messages and calls still notify you.",
                )
            };
            body = body.child(section_title(title, l)).child(group(
                [row("desktop-tray", switch)
                    .subtitle(subtitle)
                    .switch(on)
                    .on_click(move |_, _, cx| shell::set_tray(!on, cx))
                    .into_any_element()],
                INSET_PLAIN,
                l,
            ));
        }
        if !notify::bundled() {
            body = body.child(section_title("Notifications", l)).child(footnote(
                "macOS shows Songbird's notifications only from the installed app. This copy runs on its own, so they stay off.",
                l,
            ));
        }
        body = body.child(section_title("Keyboard", l)).child(group(
            [row("desktop-shortcuts", "Keyboard shortcuts")
                .tile(Icon::Keyboard)
                .trailing(key_caps("mod+/", l))
                .on_click(|_, window, cx| shortcuts(window, cx))
                .into_any_element()],
            INSET_TILE,
            l,
        ));
        div()
            .id("desktop-settings")
            .role(Role::Group)
            .aria_label("Desktop settings")
            .track_focus(&self.focus)
            .size_full()
            .on_key_down(escape_pops)
            .child(page(DESKTOP_KEY, "Desktop", Vec::new(), body, window, cx))
    }
}

// ---- the cheat sheet ---------------------------------------------------------------------

/// The keyboard shortcuts' cheat sheet.
struct CheatSheet {
    focus: FocusHandle,
}

/// Opens the cheat sheet over what is showing, or closes it when it is on top.
pub fn shortcuts(window: &mut Window, cx: &mut App) {
    let on_top = nav::state(cx).read(cx).top().is_some_and(|k| k.as_ref() == SHORTCUTS_KEY);
    if on_top {
        nav::pop(cx);
        return;
    }
    let view = cx.new(|cx| CheatSheet { focus: cx.focus_handle() });
    let focus = view.read(cx).focus.clone();
    nav::push(SHORTCUTS_KEY, view, cx);
    window.focus(&focus, cx);
}

/// A key combination in words, as a screen reader says it: "Command Shift U".
#[must_use]
pub fn spoken(keys: &str) -> String {
    let mac = cfg!(target_os = "macos");
    keys.split('+')
        .map(|key| match (key, mac) {
            ("mod", true) => "Command".to_owned(),
            ("mod", false) | ("ctrl", false) => "Ctrl".to_owned(),
            ("ctrl", true) => "Control".to_owned(),
            ("shift", _) => "Shift".to_owned(),
            ("alt", true) => "Option".to_owned(),
            ("alt", false) => "Alt".to_owned(),
            ("tab", _) => "Tab".to_owned(),
            ("enter", true) => "Return".to_owned(),
            ("enter", false) => "Enter".to_owned(),
            ("escape", _) => "Escape".to_owned(),
            ("]", _) => "Right bracket".to_owned(),
            ("[", _) => "Left bracket".to_owned(),
            (",", _) => "Comma".to_owned(),
            ("/", _) => "Slash".to_owned(),
            (other, _) => other.to_uppercase(),
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn line(at: usize, label: &'static str, keys: &'static [&'static str], l: Look) -> AnyElement {
    let said: Vec<String> = keys.iter().map(|k| spoken(k)).collect();
    let mut caps = div().flex().flex_none().items_center().gap_2();
    for (i, keys) in keys.iter().enumerate() {
        if i > 0 {
            caps = caps.child(text("or", dt::font::CAPTION, 16., l.p.muted_foreground));
        }
        caps = caps.child(key_caps(keys, l));
    }
    div()
        .id(("shortcut", at))
        .spoken(SharedString::from(format!("{label}: {}", said.join(" or "))))
        .min_h(px(l.m.row_h))
        .flex()
        .items_center()
        .gap_3()
        .px_4()
        .py_2()
        .child(div().flex_1().min_w_0().child(text(label, dt::font::BODY_DESKTOP, 20., l.p.foreground)))
        .child(caps)
        .into_any_element()
}

impl Render for CheatSheet {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let mut body = div().flex().flex_col().child(
            muted("Shortcuts work anywhere in Songbird. The menus show them next to each command too.", l)
                .px_4()
                .pt_4(),
        );
        for group_of in Group::ALL {
            let lines: Vec<AnyElement> = SHORTCUTS
                .iter()
                .enumerate()
                .filter(|(_, s)| s.group == group_of)
                .map(|(at, s)| line(at, s.label, s.keys, l))
                .collect();
            body = body
                .child(section_title(group_of.title(), l))
                .child(group(lines, INSET_PLAIN, l).bg(c(l.p.card)));
        }
        div()
            .id("shortcuts")
            .role(Role::Group)
            .aria_label("Keyboard shortcuts")
            .track_focus(&self.focus)
            .size_full()
            .on_key_down(escape_pops)
            .child(page(SHORTCUTS_KEY, "Keyboard shortcuts", Vec::new(), body, window, cx))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_said_in_words() {
        let modifier = if cfg!(target_os = "macos") { "Command" } else { "Ctrl" };
        assert_eq!(spoken("mod+shift+u"), format!("{modifier} Shift U"));
        assert_eq!(spoken("ctrl+tab").ends_with("Tab"), true);
        assert_eq!(spoken("mod+]"), format!("{modifier} Right bracket"));
    }
}
