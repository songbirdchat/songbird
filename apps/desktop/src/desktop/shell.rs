//! The desktop's own shell: what the shortcuts and the menus run, the menus themselves
//! (DT-4), the main window with its place on screen and what closing it does (DT-1), and a
//! chat in a window of its own (DT-6).

use std::path::PathBuf;
use std::time::Duration;

use gpui_kit::{
    Action, AnyView, AnyWindowHandle, App, AppContext as _, Bounds, Context, Entity, FontWeight,
    Global, Role, Subscription, TitlebarOptions, Window, WindowBounds, WindowOptions, div, point,
    prelude::*, px, size,
};
use songbird_design_tokens as dt;
use songbird_session::Lifecycle;

use super::keys::{self, Command};
use super::{announce, notify, palette, settings, tray};
use crate::core::config;
use crate::core::model::{AppModel, attempt, core, model};
use crate::design::{Icon, c, empty_state, look, overlay, toast};
use crate::shell::nav::{self, Tab};
use crate::shell::root::Root;

/// The main window's first size (NSH's).
const WINDOW: (f32, f32) = (1200., 832.);
/// The smallest the main window goes: one column.
const WINDOW_MIN: (f32, f32) = (380., 560.);
/// A chat window's first size (NSH's) and the smallest it goes.
const CHAT_WINDOW: (f32, f32) = (420., 640.);
const CHAT_WINDOW_MIN: (f32, f32) = (360., 420.);
/// How long the window's place waits to be written after it last moved.
const SAVE_AFTER: Duration = Duration::from_millis(400);

/// What this computer alone remembers about the desktop app: where the main window was, and
/// whether the menu bar (or tray) icon shows. One `key=value` a line, beside the vault.
#[derive(Debug, Clone, PartialEq)]
pub struct Prefs {
    /// The main window's place: x, y, width, height.
    pub window: Option<(f32, f32, f32, f32)>,
    /// It filled the screen.
    pub maximized: bool,
    /// The menu bar or tray icon shows, and closing the window keeps the app running there.
    pub tray: bool,
}

impl Default for Prefs {
    fn default() -> Self {
        Self {
            window: None,
            maximized: false,
            tray: true,
        }
    }
}

impl Prefs {
    fn path() -> PathBuf {
        config::data_dir().join("desktop.conf")
    }

    /// What `text` holds; a line it doesn't know is skipped.
    #[must_use]
    pub fn parse(text: &str) -> Self {
        let mut prefs = Self::default();
        for line in text.lines() {
            let Some((key, value)) = line.split_once('=') else {
                continue;
            };
            match key.trim() {
                "window" => {
                    let parts: Vec<f32> = value
                        .split(',')
                        .filter_map(|p| p.trim().parse().ok())
                        .filter(|p: &f32| p.is_finite())
                        .collect();
                    if let [x, y, w, h] = parts[..] {
                        prefs.window = Some((x, y, w, h));
                    }
                }
                "maximized" => prefs.maximized = value.trim() == "1",
                "tray" => prefs.tray = value.trim() != "0",
                _ => {}
            }
        }
        prefs
    }

    /// The file's text.
    #[must_use]
    pub fn encode(&self) -> String {
        let mut out = String::new();
        if let Some((x, y, w, h)) = self.window {
            out.push_str(&format!("window={x:.0},{y:.0},{w:.0},{h:.0}\n"));
        }
        out.push_str(&format!("maximized={}\n", u8::from(self.maximized)));
        out.push_str(&format!("tray={}\n", u8::from(self.tray)));
        out
    }

    fn load() -> Self {
        std::fs::read_to_string(Self::path())
            .map_or_else(|_| Self::default(), |text| Self::parse(&text))
    }

    fn save(&self) {
        if let Err(e) = std::fs::write(Self::path(), self.encode()) {
            log::warn!("the desktop preferences: {e}");
        }
    }
}

/// The windows and what this computer remembers.
struct Desk {
    prefs: Prefs,
    main: Option<AnyWindowHandle>,
    /// The main window is off the screen, the app running in the menu bar.
    hidden: bool,
    chat_windows: Vec<([u8; 16], AnyWindowHandle)>,
    keeper: Option<Entity<Keeper>>,
    saves: u64,
    /// Whether the File menu offers the open chat a window of its own.
    chat_open: bool,
    /// What covers a chat's own window (the photo viewer), by window.
    covers: Vec<(AnyWindowHandle, AnyView)>,
    _subscriptions: Vec<Subscription>,
}

impl Global for Desk {}

fn desk(cx: &mut App) -> &mut Desk {
    cx.global_mut::<Desk>()
}

/// Follows the main window: where it is, and when it comes to the front.
struct Keeper {
    _subscriptions: Vec<Subscription>,
}

pub fn install(cx: &mut App) {
    // The name Windows groups the app's windows and notifications under.
    cx.set_app_identity(config::APP_ID, "Songbird");
    let nav = nav::state(cx);
    let subscriptions = vec![
        cx.observe(&nav, |nav, cx| {
            let open = nav.read(cx).chat.is_some();
            if desk(cx).chat_open != open {
                desk(cx).chat_open = open;
                set_menus(cx);
            }
        }),
        cx.on_window_closed(window_closed),
    ];
    cx.set_global(Desk {
        prefs: Prefs::load(),
        main: None,
        hidden: false,
        chat_windows: Vec::new(),
        keeper: None,
        saves: 0,
        chat_open: false,
        covers: Vec::new(),
        _subscriptions: subscriptions,
    });
    keys::bind(cx);
    commands(cx);
    set_menus(cx);
    announce::install(cx);
    notify::install(cx);
    tray::install(cx);
}

/// What this computer remembers about the desktop app.
pub fn prefs(cx: &App) -> Prefs {
    cx.global::<Desk>().prefs.clone()
}

/// Shows the menu bar (or tray) icon, or takes it away; remembered on this computer.
pub fn set_tray(on: bool, cx: &mut App) {
    let desk = desk(cx);
    desk.prefs.tray = on;
    desk.prefs.save();
    tray::apply(cx);
}

// ---- commands -------------------------------------------------------------------------

fn on<A: Action>(command: Command, cx: &mut App) {
    cx.on_action(move |_: &A, cx: &mut App| run(command, cx));
}

/// Gives every action of the shortcuts and the menus its handler.
fn commands(cx: &mut App) {
    on::<keys::JumpTo>(Command::JumpTo, cx);
    on::<keys::SearchChats>(Command::SearchChats, cx);
    on::<keys::NewChat>(Command::NewChat, cx);
    on::<keys::NewGroup>(Command::NewGroup, cx);
    on::<keys::MarkRead>(Command::MarkRead, cx);
    on::<keys::ArchiveChat>(Command::Archive, cx);
    on::<keys::MuteChat>(Command::Mute, cx);
    on::<keys::DeleteChat>(Command::Delete, cx);
    on::<keys::NextChat>(Command::NextChat, cx);
    on::<keys::PreviousChat>(Command::PreviousChat, cx);
    on::<keys::ShowChats>(Command::Chats, cx);
    on::<keys::ShowCalls>(Command::Calls, cx);
    on::<keys::ShowSpaces>(Command::Spaces, cx);
    on::<keys::ShowYou>(Command::You, cx);
    on::<keys::OpenSettings>(Command::Settings, cx);
    on::<keys::ShowShortcuts>(Command::Shortcuts, cx);
    on::<keys::PopOutChat>(Command::PopOut, cx);
    on::<keys::OpenHelp>(Command::Help, cx);

    cx.on_action(|_: &keys::ServiceStatus, cx: &mut App| {
        cx.open_url("https://status.songbird.chat")
    });
    cx.on_action(|_: &keys::AboutSongbird, cx: &mut App| about(cx));
    cx.on_action(|_: &keys::HideSongbird, cx: &mut App| cx.hide());
    cx.on_action(|_: &keys::HideOthers, cx: &mut App| cx.hide_other_apps());
    cx.on_action(|_: &keys::ShowAll, cx: &mut App| cx.unhide_other_apps());
    cx.on_action(|_: &keys::Quit, cx: &mut App| cx.quit());
    cx.on_action(|_: &keys::CloseWindow, cx: &mut App| {
        in_front_window(cx, |window, cx| {
            if is_main(window, cx) {
                if should_close_main(window, cx) {
                    window.remove_window();
                }
            } else {
                overlay::forget(window, cx);
                window.remove_window();
            }
        });
    });
    cx.on_action(|_: &keys::MinimizeWindow, cx: &mut App| {
        in_front_window(cx, |window, _| window.minimize_window());
    });
    cx.on_action(|_: &keys::ZoomWindow, cx: &mut App| {
        in_front_window(cx, |window, _| window.zoom_window());
    });
    cx.on_action(|_: &keys::ToggleFullScreen, cx: &mut App| {
        in_front_window(cx, |window, _| window.toggle_fullscreen());
    });
}

/// Runs `f` in the window in front (the main one when the system names none), once the
/// action that asked has left it.
fn in_front_window(cx: &mut App, f: impl FnOnce(&mut Window, &mut App) + 'static) {
    cx.defer(move |cx| {
        let Some(window) = cx.active_window().or_else(|| main_window(cx)) else {
            return;
        };
        if let Err(e) = window.update(cx, |_, window, cx| f(window, cx)) {
            log::debug!("the window in front: {e}");
        }
    });
}

/// About Songbird: the system's panel on macOS, the About page elsewhere.
fn about(cx: &mut App) {
    #[cfg(target_os = "macos")]
    {
        let _ = cx;
        super::mac::about_panel();
    }
    #[cfg(not(target_os = "macos"))]
    in_main_window(cx, |window, cx| {
        if usable(cx) {
            crate::you::open(crate::you::Setting::About, window, cx);
        }
    });
}

/// Runs `f` in the main window, opened again or brought back when it was closed or hidden,
/// once the action that asked has left it.
pub fn in_main_window(cx: &mut App, f: impl FnOnce(&mut Window, &mut App) + 'static) {
    cx.defer(move |cx| {
        let Some(main) = main_window(cx).or_else(|| open_main_window(cx)) else {
            return;
        };
        let hidden = std::mem::take(&mut desk(cx).hidden);
        let ran = main.update(cx, |_, window, cx| {
            if hidden || !window.is_window_active() {
                window.activate_window();
            }
            f(window, cx);
        });
        if let Err(e) = ran {
            log::debug!("the main window: {e}");
        }
        if hidden {
            cx.activate(true);
        }
    });
}

/// Whether the app's commands mean anything now: a phone linked this computer, and the app
/// isn't locked.
fn usable(cx: &mut App) -> bool {
    let linked = {
        let m = model(cx).read(cx);
        m.account.is_some() && m.lifecycle == Lifecycle::Ready
    };
    linked && !crate::lock::is_locked(cx)
}

/// Runs `command`: a command on one chat acts on the chat window in front when one is, in
/// that window; everything else runs in the main window.
pub fn run(command: Command, cx: &mut App) {
    let front = cx.active_window();
    let popped = front.and_then(|w| {
        desk(cx)
            .chat_windows
            .iter()
            .find(|(_, h)| *h == w)
            .map(|(chat, h)| (*chat, *h))
    });
    if let Some((chat, handle)) = popped
        && matches!(
            command,
            Command::MarkRead | Command::Archive | Command::Mute | Command::Delete
        )
    {
        cx.defer(move |cx| {
            let _gone = handle.update(cx, |_, window, cx| {
                if usable(cx) && !overlay::is_open(window, cx) {
                    on_chat(command, chat, window, cx);
                }
            });
        });
        return;
    }
    in_main_window(cx, move |window, cx| perform(command, window, cx));
}

/// A command on one chat: Mark as read or unread, Archive, Mute, Delete.
fn on_chat(command: Command, chat: [u8; 16], window: &mut Window, cx: &mut App) {
    let Some(item) = model(cx).read(cx).chat(chat).cloned() else {
        return;
    };
    match command {
        Command::MarkRead => {
            if item.unread > 0 || item.state.marked_unread {
                attempt(
                    cx,
                    "Couldn't mark the chat as read",
                    move |core| async move { core.mark_read(chat).await },
                );
                toast::show("Marked as read", cx);
            } else {
                match core(cx).set_marked_unread(chat, true) {
                    Ok(()) => toast::show("Marked as unread", cx),
                    Err(e) => toast::show(format!("Couldn't mark the chat as unread: {e}"), cx),
                }
            }
        }
        Command::Archive => {
            let archive = !item.state.archived;
            match core(cx).set_archived(chat, archive) {
                Ok(()) => toast::show(
                    if archive {
                        "Chat archived"
                    } else {
                        "Chat unarchived"
                    },
                    cx,
                ),
                Err(e) => toast::show(format!("Couldn't archive the chat: {e}"), cx),
            }
        }
        Command::Mute => {
            let until = if item.muted {
                0
            } else {
                songbird_session::MUTED_ALWAYS
            };
            match core(cx).set_muted_until(chat, until) {
                Ok(()) => toast::show(
                    if item.muted {
                        "Notifications on"
                    } else {
                        "Notifications muted"
                    },
                    cx,
                ),
                Err(e) => toast::show(format!("Couldn't change notifications: {e}"), cx),
            }
        }
        Command::Delete => {
            let group = item.kind != songbird_session::ChatKind::Direct;
            let title = crate::chats::shown_title(&item);
            crate::chats::confirm_delete(chat, &title, group, window, cx);
        }
        _ => {}
    }
}

fn perform(command: Command, window: &mut Window, cx: &mut App) {
    // A sheet or a menu is answered first.
    if !usable(cx) || overlay::is_open(window, cx) {
        return;
    }
    if command == Command::JumpTo {
        palette::toggle(window, cx);
        return;
    }
    palette::close(window, cx);
    match command {
        Command::JumpTo => {}
        Command::SearchChats => nav::focus_search(cx),
        Command::NewChat => crate::chats::new_chat(window, cx),
        Command::NewGroup => crate::chats::new_group(window, cx),
        // Nothing open: nothing to act on (Mark all as read is the palette's, on purpose).
        Command::MarkRead | Command::Archive | Command::Mute | Command::Delete => {
            if let Some(chat) = nav::current_chat(cx) {
                on_chat(command, chat, window, cx);
            }
        }
        Command::NextChat | Command::PreviousChat => {
            // A locked chat asks for the device's check where its row is pressed.
            let inbox: Vec<[u8; 16]> = crate::chats::inbox(cx)
                .into_iter()
                .filter(|id| model(cx).read(cx).chat(*id).is_some_and(|c| !c.locked))
                .collect();
            let current = nav::current_chat(cx);
            if let Some(chat) = keys::cycle(&inbox, current, command == Command::NextChat) {
                nav::open_chat(chat, cx);
            }
        }
        Command::Chats => show_tab(Tab::Chats, cx),
        Command::Calls => show_tab(Tab::Calls, cx),
        Command::Spaces => show_tab(Tab::Spaces, cx),
        Command::You | Command::Settings => show_tab(Tab::You, cx),
        Command::Shortcuts => settings::shortcuts(window, cx),
        Command::PopOut => {
            if let Some(chat) = nav::current_chat(cx) {
                pop_out(chat, cx);
            }
        }
        Command::Help => crate::help::open(window, cx),
    }
}

fn show_tab(tab: Tab, cx: &mut App) {
    nav::pop_to_root(cx);
    nav::set_tab(tab, cx);
}

// ---- menus ----------------------------------------------------------------------------

/// The menu bar (DT-4): NSH's menus, on macOS. Windows and Linux draw none (D-0248: neither
/// puts a menu bar on an app like this one); every command is a shortcut, a palette action
/// or a button there.
#[cfg(target_os = "macos")]
fn set_menus(cx: &mut App) {
    use gpui_kit::base::input::{Copy, Cut, Paste, Redo, SelectAll, Undo};
    use gpui_kit::{Menu, MenuItem, OsAction};

    gpui_kit::actions!(songbird, [NoChatOpen]);

    // With no chat open the item names an action nothing answers, so the system greys it.
    let pop_out = if desk(cx).chat_open {
        MenuItem::action("Open chat in new window", keys::PopOutChat)
    } else {
        MenuItem::action("Open chat in new window", NoChatOpen)
    };
    cx.set_menus([
        Menu::new("Songbird").items([
            MenuItem::action("About Songbird", keys::AboutSongbird),
            MenuItem::separator(),
            MenuItem::action("Settings…", keys::OpenSettings),
            MenuItem::separator(),
            MenuItem::action("Hide Songbird", keys::HideSongbird),
            MenuItem::action("Hide Others", keys::HideOthers),
            MenuItem::action("Show All", keys::ShowAll),
            MenuItem::separator(),
            MenuItem::action("Quit Songbird", keys::Quit),
        ]),
        Menu::new("File").items([
            MenuItem::action("New chat", keys::NewChat),
            MenuItem::action("New group…", keys::NewGroup),
            MenuItem::separator(),
            pop_out,
            MenuItem::separator(),
            MenuItem::action("Close", keys::CloseWindow),
        ]),
        Menu::new("Edit").items([
            MenuItem::os_action("Undo", Undo, OsAction::Undo),
            MenuItem::os_action("Redo", Redo, OsAction::Redo),
            MenuItem::separator(),
            MenuItem::os_action("Cut", Cut, OsAction::Cut),
            MenuItem::os_action("Copy", Copy, OsAction::Copy),
            MenuItem::os_action("Paste", Paste, OsAction::Paste),
            MenuItem::os_action("Select All", SelectAll, OsAction::SelectAll),
        ]),
        Menu::new("View").items([
            MenuItem::action("Chats", keys::ShowChats),
            MenuItem::action("Calls", keys::ShowCalls),
            MenuItem::action("Spaces", keys::ShowSpaces),
            MenuItem::action("You", keys::ShowYou),
            MenuItem::separator(),
            MenuItem::action("Jump to…", keys::JumpTo),
            MenuItem::action("Search chats", keys::SearchChats),
            MenuItem::separator(),
            MenuItem::action("Toggle Full Screen", keys::ToggleFullScreen),
        ]),
        Menu::new("Chat").items([
            MenuItem::action("Next chat", keys::NextChat),
            MenuItem::action("Previous chat", keys::PreviousChat),
            MenuItem::separator(),
            MenuItem::action("Mark as read or unread", keys::MarkRead),
            MenuItem::action("Archive chat", keys::ArchiveChat),
            MenuItem::action("Mute chat", keys::MuteChat),
            MenuItem::separator(),
            MenuItem::action("Delete chat…", keys::DeleteChat),
        ]),
        Menu::new("Window").items([
            MenuItem::action("Minimize", keys::MinimizeWindow),
            MenuItem::action("Zoom", keys::ZoomWindow),
        ]),
        Menu::new("Help").items([
            MenuItem::action("Songbird help", keys::OpenHelp),
            MenuItem::action("Keyboard shortcuts", keys::ShowShortcuts),
            MenuItem::separator(),
            MenuItem::action("Service status", keys::ServiceStatus),
        ]),
    ]);
}

#[cfg(not(target_os = "macos"))]
fn set_menus(_cx: &mut App) {}

// ---- the main window ------------------------------------------------------------------

/// The main window, while it is open (on the screen or hidden in the menu bar).
pub fn main_window(cx: &App) -> Option<AnyWindowHandle> {
    cx.global::<Desk>().main
}

fn is_main(window: &Window, cx: &App) -> bool {
    main_window(cx) == Some(window.window_handle())
}

/// Where the main window opens: where it was, when that is still on a screen; else in the
/// middle of the main screen at NSH's size.
fn first_bounds(prefs: &Prefs, cx: &App) -> WindowBounds {
    let remembered = prefs.window.and_then(|(x, y, w, h)| {
        let bounds = Bounds {
            origin: point(px(x), px(y)),
            size: size(px(w.max(WINDOW_MIN.0)), px(h.max(WINDOW_MIN.1))),
        };
        // Enough of it must be on a screen to take hold of.
        let on_screen = cx.displays().iter().any(|display| {
            let seen = bounds.intersect(&display.bounds());
            seen.size.width >= px(160.) && seen.size.height >= px(120.)
        });
        on_screen.then_some(bounds)
    });
    match remembered {
        Some(bounds) if prefs.maximized => WindowBounds::Maximized(bounds),
        Some(bounds) => WindowBounds::Windowed(bounds),
        None => {
            WindowBounds::Windowed(Bounds::centered(None, size(px(WINDOW.0), px(WINDOW.1)), cx))
        }
    }
}

/// Opens the main window (DT-1): 1200 by 832 the first time, then where it was left.
pub fn open_main_window(cx: &mut App) -> Option<AnyWindowHandle> {
    let options = WindowOptions {
        window_bounds: Some(first_bounds(&prefs(cx), cx)),
        window_min_size: Some(size(px(WINDOW_MIN.0), px(WINDOW_MIN.1))),
        titlebar: Some(TitlebarOptions {
            title: Some("Songbird".into()),
            // On macOS the panes float under the traffic lights (SH-6); Windows and Linux
            // keep their own title bar (D-0248: the platform's window chrome).
            appears_transparent: cfg!(target_os = "macos"),
            traffic_light_position: Some(point(px(12.), px(12.))),
        }),
        app_id: Some(config::APP_ID.to_owned()),
        ..Default::default()
    };
    match gpui_kit::open_window(options, cx, |window, cx| cx.new(|cx| Root::new(window, cx))) {
        Ok((window, _)) => {
            crate::lock::window_opened(cx);
            let desk = desk(cx);
            desk.main = Some(window);
            desk.hidden = false;
            Some(window)
        }
        Err(e) => {
            log::error!("the main window: {e}");
            None
        }
    }
}

/// The main window's content was built: its close button, its place on screen and its
/// coming to the front are followed from here.
pub fn window_opened(window: &mut Window, cx: &mut App) {
    let keeper = cx.new(|cx| Keeper {
        _subscriptions: vec![
            cx.observe_window_bounds(window, |_, window, cx| moved(window, cx)),
            cx.observe_window_activation(window, |_, window, cx| {
                if window.is_window_active() {
                    main_came_forward(cx);
                }
            }),
        ],
    });
    window.on_window_should_close(cx, should_close_main);
    let desk = desk(cx);
    desk.main = Some(window.window_handle());
    desk.hidden = false;
    desk.keeper = Some(keeper);
}

/// The main window moved or changed size: its place is written once it rests.
fn moved(window: &mut Window, cx: &mut App) {
    let was = desk(cx).prefs.clone();
    let (bounds, maximized) = match window.window_bounds() {
        WindowBounds::Windowed(bounds) => (bounds, false),
        WindowBounds::Maximized(bounds) => (bounds, true),
        // Full screen is left as the window was before it.
        WindowBounds::Fullscreen(bounds) => (bounds, was.maximized),
    };
    let place = (
        f32::from(bounds.origin.x),
        f32::from(bounds.origin.y),
        f32::from(bounds.size.width),
        f32::from(bounds.size.height),
    );
    if was.window == Some(place) && was.maximized == maximized {
        return;
    }
    let save = {
        let desk = desk(cx);
        desk.prefs.window = Some(place);
        desk.prefs.maximized = maximized;
        desk.saves += 1;
        desk.saves
    };
    cx.spawn(async move |cx| {
        cx.background_executor().timer(SAVE_AFTER).await;
        cx.update(|cx| {
            let desk = desk(cx);
            if desk.saves == save {
                desk.prefs.save();
            }
        });
    })
    .detach();
}

/// Whether closing the main window keeps the app running in the menu bar.
fn hides_on_close(cx: &App) -> bool {
    cfg!(target_os = "macos") && prefs(cx).tray && tray::is_shown(cx)
}

/// The main window's close button, or Close in the File menu. Answers whether the window
/// really closes: with the menu bar icon showing it only leaves the screen, and the app
/// stays connected, so messages and calls still notify.
fn should_close_main(window: &mut Window, cx: &mut App) -> bool {
    desk(cx).prefs.save();
    palette::close(window, cx);
    if !hides_on_close(cx) {
        return true;
    }
    #[cfg(target_os = "macos")]
    {
        if window.is_fullscreen() {
            // A full-screen window has a space of its own: it leaves that first.
            window.toggle_fullscreen();
            let handle = window.window_handle();
            cx.spawn(async move |cx| {
                cx.background_executor()
                    .timer(Duration::from_millis(800))
                    .await;
                cx.update(|cx| {
                    let hidden = handle.update(cx, |_, window, _| super::mac::order_out(window));
                    desk(cx).hidden = hidden.unwrap_or(false);
                });
            })
            .detach();
            return false;
        }
        if super::mac::order_out(window) {
            desk(cx).hidden = true;
            return false;
        }
    }
    true
}

/// Shows the main window and brings the app to the front: opened again when it was closed,
/// put back on the screen when it was hidden. The menu bar icon, the Dock and a pressed
/// notification call this.
pub fn show_main_window(cx: &mut App) {
    in_main_window(cx, |_, cx| cx.activate(true));
}

/// A window closed.
fn window_closed(cx: &mut App, id: gpui_kit::WindowId) {
    let desk = desk(cx);
    let was_chat = desk.chat_windows.iter().any(|(_, w)| w.window_id() == id);
    desk.chat_windows.retain(|(_, w)| w.window_id() != id);
    desk.covers.retain(|(w, _)| w.window_id() != id);
    if desk.main.is_some_and(|w| w.window_id() == id) {
        desk.main = None;
        desk.hidden = false;
        desk.keeper = None;
        // macOS keeps an app without windows running (the Dock opens the window again). On
        // Windows the tray icon is the way back while it shows: the app stays connected, so
        // messages and calls still notify, and Open Songbird opens the window again where it
        // was (closing it rather than hiding it, as GPUI's activation on Windows doesn't show
        // a hidden window). Without a tray icon, and on Linux, the app ends with its window.
        if !cfg!(target_os = "macos") && !(prefs(cx).tray && tray::is_shown(cx)) {
            cx.quit();
        }
    } else if was_chat {
        // The core follows one conversation: the main window's again.
        match nav::current_chat(cx) {
            Some(chat) => crate::chat::opened(chat, cx),
            None => core(cx).close_chat(),
        }
    }
}

/// The main window came to the front: with a chat in a window of its own, the core's one
/// open conversation is the main window's again.
fn main_came_forward(cx: &mut App) {
    if desk(cx).chat_windows.is_empty() {
        return;
    }
    if let Some(chat) = nav::current_chat(cx) {
        crate::chat::opened(chat, cx);
    }
}

// ---- a chat in a window of its own ----------------------------------------------------

/// Whether a chat is open in the main window (File's "Open chat in new window" is greyed
/// without one).
#[cfg(feature = "dev-tls")]
pub fn chat_open(cx: &App) -> bool {
    cx.global::<Desk>().chat_open
}

/// The main window's close button, for the development driver: hidden in the menu bar
/// while its icon shows, else closed.
#[cfg(feature = "dev-tls")]
pub fn close_main(cx: &mut App) -> String {
    let Some(main) = main_window(cx) else {
        return "no main window".to_owned();
    };
    let closed = main.update(cx, |_, window, cx| {
        let closes = should_close_main(window, cx);
        if closes {
            window.remove_window();
        }
        closes
    });
    match closed {
        Ok(true) => "closed".to_owned(),
        Ok(false) => "hidden".to_owned(),
        Err(e) => e.to_string(),
    }
}

/// The menu bar as it is now, one menu a line, for the development driver.
#[cfg(feature = "dev-tls")]
pub fn describe_menus(cx: &App) -> String {
    use gpui_kit::OwnedMenuItem;
    let Some(menus) = cx.get_menus() else {
        return "no menu bar".to_owned();
    };
    menus
        .iter()
        .map(|menu| {
            let items: Vec<String> = menu
                .items
                .iter()
                .map(|item| match item {
                    OwnedMenuItem::Separator => "—".to_owned(),
                    OwnedMenuItem::Action { name, action, .. } => {
                        format!("{name} ({})", action.name())
                    }
                    OwnedMenuItem::Submenu(sub) => format!("{} ›", sub.name),
                    OwnedMenuItem::SystemMenu(_) => "(system menu)".to_owned(),
                })
                .collect();
            format!("{}: {}", menu.name, items.join(" · "))
        })
        .collect::<Vec<_>>()
        .join(" | ")
}

/// A chat window, for the development driver: the one opened last.
#[cfg(feature = "dev-tls")]
pub fn chat_window(cx: &App) -> Option<AnyWindowHandle> {
    cx.global::<Desk>().chat_windows.last().map(|(_, w)| *w)
}

/// Opens `chat` in a window of its own (DT-6): 420 by 640, titled with the chat's name. A
/// chat that has one already gets it brought to the front.
pub fn pop_out(chat: [u8; 16], cx: &mut App) {
    cx.defer(move |cx| {
        let open = desk(cx)
            .chat_windows
            .iter()
            .find(|(id, _)| *id == chat)
            .map(|(_, w)| *w);
        if let Some(window) = open {
            if window
                .update(cx, |_, window, _| window.activate_window())
                .is_ok()
            {
                return;
            }
            desk(cx).chat_windows.retain(|(id, _)| *id != chat);
        }
        let title = window_title(chat, cx);
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                None,
                size(px(CHAT_WINDOW.0), px(CHAT_WINDOW.1)),
                cx,
            ))),
            window_min_size: Some(size(px(CHAT_WINDOW_MIN.0), px(CHAT_WINDOW_MIN.1))),
            titlebar: Some(TitlebarOptions {
                title: Some(title.into()),
                appears_transparent: false,
                traffic_light_position: None,
            }),
            app_id: Some(config::APP_ID.to_owned()),
            ..Default::default()
        };
        let opened = gpui_kit::open_window(options, cx, |window, cx| {
            cx.new(|cx| ChatWindow::new(chat, window, cx))
        });
        match opened {
            Ok((window, _)) => {
                crate::lock::window_opened(cx);
                desk(cx).chat_windows.push((chat, window));
            }
            Err(e) => {
                log::error!("a chat's window: {e}");
                toast::show("Couldn't open the chat in a new window", cx);
            }
        }
    });
}

/// Whether `window` is a chat's own window (DT-6), not the main one.
pub fn is_chat_window(window: &Window, cx: &mut App) -> bool {
    let handle = window.window_handle();
    desk(cx).chat_windows.iter().any(|(_, w)| *w == handle)
}

/// Covers a chat's own window with `view` (the photo viewer), or takes the cover off with
/// `None`. The main window shows such views as pages instead.
pub fn cover(window: &mut Window, view: Option<AnyView>, cx: &mut App) {
    let handle = window.window_handle();
    let covers = &mut desk(cx).covers;
    covers.retain(|(w, _)| *w != handle);
    if let Some(view) = view {
        covers.push((handle, view));
    }
    window.refresh();
}

fn cover_of(handle: AnyWindowHandle, cx: &mut App) -> Option<AnyView> {
    desk(cx)
        .covers
        .iter()
        .find(|(w, _)| *w == handle)
        .map(|(_, v)| v.clone())
}

/// Songbird left the front: a locked chat open anywhere closes, so it asks for the device's
/// check again next time, as opening it did (a chat's own window goes; the main window goes
/// back to the list).
pub fn close_locked_chats(cx: &mut App) {
    let locked = |chat: [u8; 16], cx: &App| model(cx).read(cx).chat(chat).is_some_and(|c| c.locked);
    let windows: Vec<([u8; 16], AnyWindowHandle)> = desk(cx).chat_windows.clone();
    for (chat, handle) in windows {
        if locked(chat, cx) {
            let _gone = handle.update(cx, |_, window, cx| {
                overlay::forget(window, cx);
                window.remove_window();
            });
            desk(cx).chat_windows.retain(|(id, _)| *id != chat);
        }
    }
    if nav::current_chat(cx).is_some_and(|chat| locked(chat, cx)) {
        nav::close_chat(cx);
    }
}

/// A chat window's title: the app's name while the app is locked, since the title shows in the
/// Dock, the window switcher and screen readers over the lock (PHX-M6).
fn window_title(chat: [u8; 16], cx: &mut App) -> String {
    if crate::lock::is_locked(cx) {
        return "Songbird".to_owned();
    }
    chat_title(chat, cx)
}

fn chat_title(chat: [u8; 16], cx: &App) -> String {
    model(cx)
        .read(cx)
        .chat(chat)
        .map(|c| c.title.clone())
        .filter(|t| !t.is_empty())
        .unwrap_or_else(|| "Chat".to_owned())
}

/// The content of a chat's own window: the whole conversation, with its own sheets, menus
/// and toasts over it.
struct ChatWindow {
    chat: [u8; 16],
    model: Entity<AppModel>,
    conversation: AnyView,
    title: String,
    _subscriptions: Vec<Subscription>,
}

impl ChatWindow {
    fn new(chat: [u8; 16], window: &mut Window, cx: &mut Context<Self>) -> Self {
        let model = model(cx);
        let toasts = toast::state(cx);
        let layer = overlay::state(window, cx);
        let announcements = announce::state(cx);
        let subscriptions = vec![
            cx.observe_in(&model, window, |this, _, window, cx| {
                this.retitle(window, cx);
                // The chat was deleted or left: its window goes with it.
                let gone = {
                    let m = this.model.read(cx);
                    m.account.is_none() || m.chat(this.chat).is_none()
                };
                if gone {
                    overlay::forget(window, cx);
                    window.remove_window();
                }
                cx.notify();
            }),
            cx.observe(&toasts, |_, _, cx| cx.notify()),
            cx.observe(&layer, |_, _, cx| cx.notify()),
            cx.observe(&announcements, |_, _, cx| cx.notify()),
            cx.observe_window_appearance(window, |_, _, cx| cx.notify()),
            cx.observe_window_activation(window, |this, window, cx| {
                if window.is_window_active() {
                    // The core follows one conversation: this window's while it is in front.
                    crate::chat::opened(this.chat, cx);
                }
                // Which of the app's windows is in front settles once both have heard.
                cx.defer(|cx| core(cx).set_app_focused(cx.active_window().is_some()));
                cx.notify();
            }),
            cx.observe_window_bounds(window, |_, _, cx| cx.notify()),
        ];
        window.on_window_should_close(cx, |window, cx| {
            overlay::forget(window, cx);
            true
        });
        crate::chat::opened(chat, cx);
        Self {
            chat,
            model,
            conversation: crate::chat::standalone_conversation(chat, window, cx),
            title: window_title(chat, cx),
            _subscriptions: subscriptions,
        }
    }

    /// Titles the window again when the chat's name or the lock changed.
    fn retitle(&mut self, window: &mut Window, cx: &mut App) {
        let title = window_title(self.chat, cx);
        if title != self.title {
            window.set_window_title(&title);
            self.title = title;
        }
    }
}

impl Render for ChatWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        self.retitle(window, cx);
        // While the app is locked a chat's window shows nothing of the chat.
        let content = if crate::lock::is_locked(cx) {
            div()
                .id("chat-window-locked")
                .role(Role::Button)
                .aria_label("Songbird is locked. Unlock it in the main window.")
                .size_full()
                .cursor_pointer()
                .on_click(|_, _, cx| show_main_window(cx))
                .child(empty_state(
                    Icon::Lock,
                    "Songbird is locked",
                    "Unlock it in the main window.",
                    None,
                    l,
                ))
                .into_any_element()
        } else {
            self.conversation.clone().into_any_element()
        };
        let cover = (!crate::lock::is_locked(cx))
            .then(|| cover_of(window.window_handle(), cx))
            .flatten();
        div()
            .id("chat-window")
            .relative()
            .size_full()
            .bg(c(l.p.background))
            .text_size(px(dt::font::BODY_DESKTOP))
            .font_weight(FontWeight::NORMAL)
            .text_color(c(l.p.foreground))
            .child(content)
            .children(cover.map(|view| div().absolute().inset_0().child(view)))
            .child(overlay::layer(window, cx))
            .children(toast::layer(84., window, cx))
            .children(announce::region(window, cx))
    }
}

/// What the development driver's `state` says about the desktop's side.
#[cfg(feature = "dev-tls")]
pub fn describe(cx: &mut App) -> String {
    let (hidden, chats, prefs, main) = {
        let desk = cx.global::<Desk>();
        (
            desk.hidden,
            desk.chat_windows.len(),
            desk.prefs.clone(),
            desk.main,
        )
    };
    let place = |b: Bounds<gpui_kit::Pixels>| {
        format!(
            "{:.0},{:.0},{:.0}x{:.0}",
            f32::from(b.origin.x),
            f32::from(b.origin.y),
            f32::from(b.size.width),
            f32::from(b.size.height)
        )
    };
    let window = main
        .and_then(|w| w.update(cx, |_, window, _| place(window.bounds())).ok())
        .unwrap_or_else(|| "closed".to_owned());
    format!(
        "window={window} hidden={hidden} remembered={:?} chat-windows={chats} palette={} {} {} {}",
        prefs
            .window
            .map(|(x, y, w, h)| format!("{x:.0},{y:.0},{w:.0}x{h:.0}")),
        palette::is_open(cx),
        tray::describe(cx),
        notify::describe(cx),
        super::login::describe(),
    ) + &format!(" said={:?}", announce::said(cx).last())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_preferences_survive_the_file() {
        let prefs = Prefs {
            window: Some((12., -40., 900., 700.)),
            maximized: true,
            tray: false,
        };
        assert_eq!(Prefs::parse(&prefs.encode()), prefs);
        assert_eq!(Prefs::parse(""), Prefs::default());
        assert_eq!(
            Prefs::parse("window=1,2,3\nother=9\ntray=1\n"),
            Prefs::default()
        );
    }
}
