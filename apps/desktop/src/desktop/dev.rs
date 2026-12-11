//! The development driver's `desk` commands (`src/dev.rs` hands them here): what a person
//! does with the menu bar, the menu bar icon, the notification centre and the window's own
//! buttons, none of which is in the main window's accessibility tree.
//!
//! - `desk menu <item>`: chooses a menu bar item, by its action (`about`, `settings`,
//!   `new-chat`, `new-group`, `pop-out`, `close`, `chats`, `calls`, `spaces`, `you`, `jump`,
//!   `search`, `fullscreen`, `next`, `previous`, `mark-read`, `minimize`, `zoom`, `help`,
//!   `shortcuts`, `status`);
//! - `desk menus`: lists the menu bar as it is now;
//! - `desk tray <open|new-chat|switch>`: chooses an item of the menu bar icon's menu;
//! - `desk notice <title>` / `desk notice-read <title>`: presses the last notification shown
//!   for that chat, or its Mark as read button;
//! - `desk close`: the main window's close button (`desk close chat`: a chat window's);
//!   `desk reopen`: the Dock icon;
//! - `desk window <main|chat>`: which window the driver draws, shoots and types into;
//! - `desk login <on|off>`: the Open at login switch, without the page;
//! - `desk state`: the windows, the tray, the badge, the notices, the login item.

use gpui_kit::{AnyWindowHandle, App, Global};

use super::{keys, login, notify, shell, tray};

#[derive(Default)]
struct Driven(Option<AnyWindowHandle>);

impl Global for Driven {}

pub fn driven_window(cx: &App) -> Option<AnyWindowHandle> {
    let chosen = cx.try_global::<Driven>().and_then(|d| d.0)?;
    cx.windows().contains(&chosen).then_some(chosen)
}

pub fn run(command: &str, rest: &str, cx: &mut App) -> String {
    let rest = rest.trim();
    match command {
        "menu" => menu(rest, cx),
        "menus" => shell::describe_menus(cx),
        "tray" => {
            let pick = match rest {
                "open" => tray::Pick::Open,
                "new-chat" => tray::Pick::NewChat,
                "switch" => tray::Pick::Switch,
                other => return format!("no tray item {other}"),
            };
            if !tray::is_shown(cx) {
                return "the menu bar icon is hidden".to_owned();
            }
            tray::picked(pick, cx);
            "ok".to_owned()
        }
        "notice" => notify::press_last(rest, false, cx),
        "notice-read" => notify::press_last(rest, true, cx),
        "close" if rest == "chat" => match shell::chat_window(cx) {
            // A chat window's close button.
            Some(window) => window
                .update(cx, |_, window, cx| {
                    crate::design::overlay::forget(window, cx);
                    window.remove_window();
                })
                .map_or_else(|e| e.to_string(), |()| "closed".to_owned()),
            None => "no chat window".to_owned(),
        },
        "close" => shell::close_main(cx),
        "reopen" => {
            shell::show_main_window(cx);
            "ok".to_owned()
        }
        "window" => {
            let chosen = match rest {
                "main" => None,
                "chat" => match shell::chat_window(cx) {
                    Some(window) => Some(window),
                    None => return "no chat window".to_owned(),
                },
                other => return format!("no window {other}"),
            };
            cx.set_global(Driven(chosen));
            "ok".to_owned()
        }
        "login" => match login::set(rest == "on") {
            Ok(status) => format!("{status:?}"),
            Err(why) => format!("refused: {why}"),
        },
        "state" => shell::describe(cx),
        other => format!("no desk command {other}"),
    }
}

fn menu(item: &str, cx: &mut App) -> String {
    use keys::*;
    let action: Box<dyn gpui_kit::Action> = match item {
        "about" => Box::new(AboutSongbird),
        "settings" => Box::new(OpenSettings),
        "new-chat" => Box::new(NewChat),
        "new-group" => Box::new(NewGroup),
        "pop-out" => Box::new(PopOutChat),
        "close" => Box::new(CloseWindow),
        "chats" => Box::new(ShowChats),
        "calls" => Box::new(ShowCalls),
        "spaces" => Box::new(ShowSpaces),
        "you" => Box::new(ShowYou),
        "jump" => Box::new(JumpTo),
        "search" => Box::new(SearchChats),
        "fullscreen" => Box::new(ToggleFullScreen),
        "next" => Box::new(NextChat),
        "previous" => Box::new(PreviousChat),
        "mark-read" => Box::new(MarkRead),
        "minimize" => Box::new(MinimizeWindow),
        "zoom" => Box::new(ZoomWindow),
        "help" => Box::new(OpenHelp),
        "shortcuts" => Box::new(ShowShortcuts),
        "status" => Box::new(ServiceStatus),
        other => return format!("no menu item {other}"),
    };
    if item == "pop-out" && !shell::chat_open(cx) {
        return "greyed: no chat is open".to_owned();
    }
    cx.dispatch_action(action.as_ref());
    "ok".to_owned()
}
