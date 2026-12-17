//! The development driver: runs the real app from a script, the way a person with a screen
//! reader would (D-0285). Only in builds made for the development backend (`dev-tls`); a
//! release build has none of this.
//!
//! With `SONGBIRD_DEV_DRIVER` naming a directory, the app reads commands appended to
//! `<dir>/commands`, one a line, and appends what each did to `<dir>/results`:
//!
//! - `press <name>`: presses the first control whose accessible name starts with `<name>`,
//!   through the platform's accessibility tree (so a control a screen reader can't reach
//!   can't be pressed here either);
//! - `click <name>`, `rclick <name>`, `dclick <name>`, `hover <name>`: the mouse, at the middle
//!   of the first element with that name (a right click opens a context menu); `clickat <x>
//!   <y>` and `rclickat <x> <y>` at a point of the window; `scroll <x> <y> <points>` turns
//!   the wheel there (a positive number goes down the page);
//! - `focus <name>`: gives that control the keyboard, as a screen reader would;
//! - `files <path>…`: sends those files to the open chat, as a drop on the window does;
//! - `scene <path>`: reads a picture or video as "Choose a picture…" does and opens the
//!   framer for the open chat;
//! - `key <keystroke>`: a key as GPUI writes it (`cmd-k`, `enter`, `escape`, `shift-tab`);
//! - `type <text>`: types the text into whatever has the focus;
//! - `tab <chats|calls|spaces|you>`, `chat <title>`: goes there;
//! - `setting <name>`: opens that settings page (`profile`, `privacy`, `linkeddevices`, …);
//! - `open <what>`: opens a page by its area's own function: `plans`, `invite`, `backups`,
//!   `help`, `lock`, `desktop`, `shortcuts`, `new-chat`, `new-group`, `new-space`, `channels`,
//!   and for the open chat `info`, `pop-out`, `voice`, `video`;
//! - `size <width> <height>`: resizes the main window;
//! - `tree <name>`: writes the accessibility tree to `<dir>/<name>.txt`;
//! - `shot <name>`: writes the main window's picture to `<dir>/<name>.png`;
//! - `a11y <name>`: writes GPUI's own accessibility tree to `<dir>/<name>.json`;
//! - `desk <command>`: the menu bar, the menu bar icon, notifications and the windows
//!   (`src/desktop/dev.rs` lists them);
//! - `state`: says where the core and the window are;
//! - `call`: says where the call is, as the call layer shows it, and the call going on on
//!   another of this account's devices (D-0319);
//! - `sleep <ms>`: waits.

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::time::Duration;

use gpui_kit::{
    AnyWindowHandle, App, AsyncApp, Keystroke, Modifiers, MouseButton, MouseDownEvent,
    MouseMoveEvent, MouseUpEvent, OperatingSystem, Pixels, PlatformInput, Point, ScrollDelta,
    ScrollEvent, point, px, size,
};

use crate::core::model::model;
use crate::shell::nav::{self, Tab};

/// Starts the driver when `SONGBIRD_DEV_DRIVER` names a directory.
pub fn install(window: AnyWindowHandle, cx: &mut App) {
    let Some(dir) = std::env::var_os("SONGBIRD_DEV_DRIVER").map(PathBuf::from) else {
        return;
    };
    if let Err(e) = std::fs::create_dir_all(&dir) {
        log::warn!("the driver's directory: {e}");
        return;
    }
    cx.spawn(async move |cx| follow(dir, window, cx).await)
        .detach();
}

fn report(dir: &Path, line: &str) {
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join("results"))
    {
        let _written = writeln!(file, "{line}");
    }
}

async fn follow(dir: PathBuf, window: AnyWindowHandle, cx: &mut AsyncApp) {
    let commands = dir.join("commands");
    // Commands written before this run belong to an earlier one.
    let mut done = std::fs::read_to_string(&commands).map_or(0, |all| all.lines().count());
    // The platform's tree is built once something reads it, as a screen reader would: read
    // it now, so the first command already finds the controls.
    cx.background_executor()
        .timer(Duration::from_millis(300))
        .await;
    cx.update(|cx| {
        drop(platform::tree());
        frame(window, cx);
    });
    loop {
        cx.background_executor()
            .timer(Duration::from_millis(120))
            .await;
        let Ok(all) = std::fs::read_to_string(&commands) else {
            continue;
        };
        let lines: Vec<&str> = all.lines().collect();
        // Only whole lines: a command still being written waits for its newline.
        let whole = if all.ends_with('\n') {
            lines.len()
        } else {
            lines.len().saturating_sub(1)
        };
        while done < whole {
            let line = lines[done].trim().to_owned();
            done += 1;
            if line.is_empty() {
                continue;
            }
            let (verb, rest) = line.split_once(' ').unwrap_or((line.as_str(), ""));
            // A chat's own window, once `desk window chat` chose it.
            let window = cx
                .update(|cx| crate::desktop::driven_window(cx))
                .unwrap_or(window);
            let outcome = match verb {
                "sleep" => {
                    let ms = rest.trim().parse().unwrap_or(300);
                    cx.background_executor()
                        .timer(Duration::from_millis(ms))
                        .await;
                    "ok".to_owned()
                }
                "shot" => {
                    // Let what the last command changed arrive, then draw it.
                    cx.background_executor()
                        .timer(Duration::from_millis(350))
                        .await;
                    cx.update(|cx| frame(window, cx));
                    let path = dir.join(format!("{}.png", rest.trim()));
                    cx.update(|cx| shot(&path, window, cx))
                }
                _ => {
                    cx.update(|cx| frame(window, cx));
                    let outcome = cx.update(|cx| run(verb, rest, &dir, window, cx));
                    cx.background_executor()
                        .timer(Duration::from_millis(250))
                        .await;
                    cx.update(|cx| frame(window, cx));
                    outcome
                }
            };
            report(&dir, &format!("{line} => {outcome}"));
        }
    }
}

/// Draws the window now. A window nobody can see (the screen is locked, or another window
/// covers it) gets no frames from the system, and the accessibility tree is built with a
/// frame: the driver draws so that a script runs the same with nobody at the screen. Twice,
/// because the tree is built on the frame after the one that noticed a reader.
fn frame(window: AnyWindowHandle, cx: &mut App) {
    for _ in 0..2 {
        let drawn = window.update(cx, |_, window, cx| {
            window.refresh();
            let arena = window.draw(cx);
            arena.clear(cx);
        });
        if drawn.is_err() {
            break;
        }
    }
}

/// Writes the main window's picture to `path`: the frame GPUI last drew, rendered again into
/// an image (no screen-recording permission is asked, and nothing else on screen is in it).
#[cfg(feature = "dev-shots")]
fn shot(path: &Path, window: AnyWindowHandle, cx: &mut App) -> String {
    let image = window.update(cx, |_, window, _| window.render_to_image());
    match image {
        Ok(Ok(image)) => image
            .save(path)
            .map_or_else(|e| e.to_string(), |()| "ok".to_owned()),
        Ok(Err(e)) => e.to_string(),
        Err(e) => e.to_string(),
    }
}

/// Writes the main window's picture to `path` with the system's own screen capture, which
/// asks for the screen-recording permission (the `dev-shots` feature needs none).
#[cfg(not(feature = "dev-shots"))]
fn shot(path: &Path, _window: AnyWindowHandle, _cx: &mut App) -> String {
    platform::shot(path)
}

/// The mouse at `at`: moved there, and pressed and let go for a click.
fn mouse(verb: &str, at: Point<Pixels>, window: AnyWindowHandle, cx: &mut App) -> String {
    let button = if verb == "rclick" {
        MouseButton::Right
    } else {
        MouseButton::Left
    };
    let clicks = if verb == "dclick" { 2 } else { 1 };
    let done = window.update(cx, |_, window, cx| {
        window.dispatch_event(
            PlatformInput::MouseMove(MouseMoveEvent {
                position: at,
                pressed_button: None,
                modifiers: Modifiers::default(),
            }),
            cx,
        );
        if verb == "hover" {
            return;
        }
        for count in 1..=clicks {
            window.dispatch_event(
                PlatformInput::MouseDown(MouseDownEvent {
                    button,
                    position: at,
                    modifiers: Modifiers::default(),
                    click_count: count,
                    first_mouse: false,
                }),
                cx,
            );
            window.dispatch_event(
                PlatformInput::MouseUp(MouseUpEvent {
                    button,
                    position: at,
                    modifiers: Modifiers::default(),
                    click_count: count,
                }),
                cx,
            );
        }
    });
    done.map_or_else(
        |e| e.to_string(),
        |()| format!("at {:.0},{:.0}", f32::from(at.x), f32::from(at.y)),
    )
}

/// The system this build runs on, for the keys a command names.
const fn host() -> OperatingSystem {
    if cfg!(target_os = "macos") {
        OperatingSystem::Mac
    } else if cfg!(target_os = "windows") {
        OperatingSystem::Windows
    } else {
        OperatingSystem::Linux
    }
}

fn run(verb: &str, rest: &str, dir: &Path, window: AnyWindowHandle, cx: &mut App) -> String {
    match verb {
        "press" => platform::press(rest.trim()),
        "focus" => platform::focus(rest.trim()),
        "click" | "rclick" | "dclick" | "hover" => match platform::middle(rest.trim()) {
            Some((x, y)) => mouse(verb, point(px(x), px(y)), window, cx),
            None => format!("nothing is named {}", rest.trim()),
        },
        "clickat" | "rclickat" => {
            let mut parts = rest
                .split_whitespace()
                .filter_map(|p| p.parse::<f32>().ok());
            match (parts.next(), parts.next()) {
                (Some(x), Some(y)) => mouse(
                    if verb == "clickat" { "click" } else { "rclick" },
                    point(px(x), px(y)),
                    window,
                    cx,
                ),
                _ => format!("{verb} <x> <y>"),
            }
        }
        "scroll" => {
            let mut parts = rest
                .split_whitespace()
                .filter_map(|p| p.parse::<f32>().ok());
            match (parts.next(), parts.next(), parts.next()) {
                (Some(x), Some(y), Some(down)) => {
                    let at = point(px(x), px(y));
                    let done = window.update(cx, |_, window, cx| {
                        window.dispatch_event(
                            PlatformInput::MouseMove(MouseMoveEvent {
                                position: at,
                                pressed_button: None,
                                modifiers: Modifiers::default(),
                            }),
                            cx,
                        );
                        window.dispatch_event(
                            PlatformInput::Scroll(ScrollEvent {
                                position: at,
                                delta: ScrollDelta::Pixels(point(px(0.), px(-down))),
                                ..ScrollEvent::default()
                            }),
                            cx,
                        );
                    });
                    done.map_or_else(
                        |e| e.to_string(),
                        |()| format!("scrolled {down:.0} at {x:.0},{y:.0}"),
                    )
                }
                _ => "scroll <x> <y> <points down>".to_owned(),
            }
        }
        "files" => {
            let Some(chat) = nav::current_chat(cx) else {
                return "no chat is open".to_owned();
            };
            let paths: Vec<PathBuf> = rest.split_whitespace().map(PathBuf::from).collect();
            window
                .update(cx, |_, window, cx| {
                    crate::rich::send_files(chat, paths, window, cx)
                })
                .map_or_else(|e| e.to_string(), |()| "ok".to_owned())
        }
        "scene" => {
            let Some(chat) = nav::current_chat(cx) else {
                return "no chat is open".to_owned();
            };
            let path = PathBuf::from(rest.trim());
            window
                .update(cx, |_, window, cx| {
                    crate::info::scene::choose_file(chat, &path, window, cx)
                })
                .unwrap_or_else(|e| e.to_string())
        }
        "a11y" => {
            let json = window.update(cx, |_, window, _| {
                format!(
                    "enabled={} active={}\n{}",
                    window.is_a11y_enabled(),
                    window.is_a11y_active(),
                    window.debug_a11y_tree_json().unwrap_or_default()
                )
            });
            match json {
                Ok(json) => std::fs::write(dir.join(format!("{}.json", rest.trim())), json)
                    .map_or_else(|e| e.to_string(), |()| "ok".to_owned()),
                Err(e) => e.to_string(),
            }
        }
        "state" => {
            let tab = nav::state(cx).read(cx).tab;
            let said = {
                let m = model(cx).read(cx);
                format!(
                    "lifecycle={:?} linked={} link={:?} chats={} tab={:?}",
                    m.lifecycle,
                    m.account.is_some(),
                    m.link,
                    m.chats.len(),
                    tab,
                )
            };
            format!("{said} {}", crate::desktop::drive("state", "", cx))
        }
        "call" => crate::calls::describe(cx),
        "desk" => {
            let (command, rest) = rest.trim().split_once(' ').unwrap_or((rest.trim(), ""));
            crate::desktop::drive(command, rest, cx)
        }
        "tree" => {
            let tree = platform::tree();
            match std::fs::write(dir.join(format!("{}.txt", rest.trim())), tree) {
                Ok(()) => "ok".to_owned(),
                Err(e) => e.to_string(),
            }
        }
        "key" => match Keystroke::parse_with_os(rest.trim(), host()) {
            Ok(keystroke) => window
                .update(cx, |_, window, cx| window.dispatch_keystroke(keystroke, cx))
                .map_or_else(|e| e.to_string(), |handled| format!("handled={handled}")),
            Err(e) => e.to_string(),
        },
        "type" => {
            let typed = window.update(cx, |_, window, cx| {
                for ch in rest.chars() {
                    let key = if ch == ' ' {
                        "space".to_owned()
                    } else {
                        ch.to_lowercase().to_string()
                    };
                    let keystroke = Keystroke {
                        modifiers: Modifiers {
                            shift: ch.is_uppercase(),
                            ..Modifiers::default()
                        },
                        key,
                        key_char: Some(ch.to_string()),
                    };
                    window.dispatch_keystroke(keystroke, cx);
                }
            });
            typed.map_or_else(|e| e.to_string(), |()| "ok".to_owned())
        }
        "setting" => {
            use crate::you::Setting;
            let wanted = rest.trim().to_lowercase();
            let found = Setting::ALL
                .into_iter()
                .find(|s| format!("{s:?}").to_lowercase() == wanted.replace([' ', '-'], ""));
            match found {
                Some(setting) => window
                    .update(cx, |_, window, cx| crate::you::open(setting, window, cx))
                    .map_or_else(|e| e.to_string(), |()| "ok".to_owned()),
                None => format!("no setting {wanted}"),
            }
        }
        "open" => {
            let chat = nav::current_chat(cx);
            let what = rest.trim().to_owned();
            window
                .update(cx, |_, window, cx| match (what.as_str(), chat) {
                    ("plans", _) => crate::plans::open(window, cx),
                    ("invite", _) => crate::plans::invite(window, cx),
                    ("backups", _) => crate::backups::open(window, cx),
                    ("help", _) => crate::help::open(window, cx),
                    ("lock", _) => crate::lock::open_settings(window, cx),
                    ("desktop", _) => crate::desktop::open_settings(window, cx),
                    ("shortcuts", _) => crate::desktop::shortcuts(window, cx),
                    ("new-chat", _) => crate::chats::new_chat(window, cx),
                    ("new-group", _) => crate::chats::new_group(window, cx),
                    ("new-space", _) => crate::spaces::new_space(window, cx),
                    ("channels", _) => crate::spaces::find_channels(window, cx),
                    ("info", Some(chat)) => crate::info::open(chat, window, cx),
                    ("pop-out", Some(chat)) => crate::desktop::pop_out(chat, cx),
                    ("voice", Some(chat)) => crate::calls::start(chat, false, window, cx),
                    ("video", Some(chat)) => crate::calls::start(chat, true, window, cx),
                    _ => {}
                })
                .map_or_else(|e| e.to_string(), |()| "ok".to_owned())
        }
        "tab" => {
            let tab = match rest.trim() {
                "chats" => Tab::Chats,
                "calls" => Tab::Calls,
                "spaces" => Tab::Spaces,
                "you" => Tab::You,
                other => return format!("no destination {other}"),
            };
            nav::set_tab(tab, cx);
            "ok".to_owned()
        }
        "chat" => {
            let wanted = rest.trim();
            let found = model(cx)
                .read(cx)
                .chats
                .iter()
                .find(|c| c.title == wanted)
                .map(|c| c.id);
            match found {
                Some(chat) => {
                    nav::open_chat(chat, cx);
                    "ok".to_owned()
                }
                None => format!("no chat titled {wanted}"),
            }
        }
        "size" => {
            let mut parts = rest
                .split_whitespace()
                .filter_map(|p| p.parse::<f32>().ok());
            match (parts.next(), parts.next()) {
                (Some(w), Some(h)) => window
                    .update(cx, |_, window, _| window.resize(size(px(w), px(h))))
                    .map_or_else(|e| e.to_string(), |()| "ok".to_owned()),
                _ => "size <width> <height>".to_owned(),
            }
        }
        other => format!("unknown command {other}"),
    }
}

/// What the platform's accessibility API gives a screen reader, read from inside the app.
#[cfg(target_os = "macos")]
#[allow(
    unsafe_code,
    reason = "AppKit's accessibility getters are Objective-C messages; objc2 marks every send unsafe"
)]
mod platform {
    #[cfg(not(feature = "dev-shots"))]
    use std::path::Path;

    use objc2::rc::Retained;
    use objc2::runtime::AnyObject;
    use objc2::{MainThreadMarker, msg_send};
    use objc2_app_kit::NSApplication;
    use objc2_foundation::{NSArray, NSRect, NSString};

    struct Node {
        /// Where it is on the screen (AppKit's coordinates: the origin is bottom-left).
        frame: NSRect,
        /// The frame of the window it is in.
        window: NSRect,
        depth: usize,
        role: String,
        label: String,
        title: String,
        value: String,
        selected: bool,
        can_press: bool,
        object: Retained<AnyObject>,
    }

    impl Node {
        /// What VoiceOver speaks as the name: AccessKit puts it in the title, the label, or,
        /// for a list box option, the value.
        fn name(&self) -> &str {
            [&self.title, &self.label, &self.value]
                .into_iter()
                .find(|s| !s.is_empty())
                .map_or("", String::as_str)
        }
    }

    fn text(s: Option<Retained<NSString>>) -> String {
        s.map(|s| s.to_string()).unwrap_or_default()
    }

    fn walk(object: Retained<AnyObject>, window: NSRect, depth: usize, out: &mut Vec<Node>) {
        let o: &AnyObject = &object;
        // SAFETY: every receiver is an NSView or an NSAccessibilityElement, which answer
        // these NSAccessibility getters (nil or NO where an element has none).
        // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
        let (role, label, title, value, selected, can_press, frame, children) = unsafe {
            let value: Option<Retained<AnyObject>> = msg_send![o, accessibilityValue];
            let value = value.map(|v| {
                let d: Retained<NSString> = msg_send![&*v, description];
                d.to_string()
            });
            let can_press: bool = msg_send![o, isAccessibilitySelectorAllowed: objc2::sel!(accessibilityPerformPress)];
            let children: Option<Retained<NSArray<AnyObject>>> =
                msg_send![o, accessibilityChildren];
            (
                text(msg_send![o, accessibilityRole]),
                text(msg_send![o, accessibilityLabel]),
                text(msg_send![o, accessibilityTitle]),
                value.unwrap_or_default(),
                msg_send![o, isAccessibilitySelected],
                can_press,
                msg_send![o, accessibilityFrame],
                children,
            )
        };
        out.push(Node {
            frame,
            window,
            depth,
            role,
            label,
            title,
            value,
            selected,
            can_press,
            object,
        });
        if let Some(children) = children {
            for child in children.iter() {
                walk(child, window, depth + 1, out);
            }
        }
    }

    fn nodes() -> Vec<Node> {
        let mut out = Vec::new();
        let Some(mtm) = MainThreadMarker::new() else {
            return out;
        };
        let app = NSApplication::sharedApplication(mtm);
        for window in app.windows().iter() {
            if let Some(view) = window.contentView() {
                let frame = window.frame();
                walk(
                    Retained::into_super(Retained::into_super(view)).into(),
                    frame,
                    0,
                    &mut out,
                );
            }
        }
        out
    }

    /// The tree as text, one element a line.
    pub fn tree() -> String {
        let mut out = String::new();
        for node in nodes() {
            out.push_str(&"  ".repeat(node.depth));
            out.push_str(&node.role);
            for (key, value) in [
                ("label", &node.label),
                ("title", &node.title),
                ("value", &node.value),
            ] {
                if !value.is_empty() {
                    out.push_str(&format!(" {key}={value:?}"));
                }
            }
            if node.selected {
                out.push_str(" selected");
            }
            if node.can_press {
                out.push_str(" press");
            }
            out.push('\n');
        }
        out
    }

    /// The first node `fits` and named exactly `name`, else the first whose name starts with it
    /// (so "Block" finds an alert's Block button before its "Block Mara?" title).
    fn named<'a>(nodes: &'a [Node], name: &str, fits: impl Fn(&Node) -> bool) -> Option<&'a Node> {
        nodes
            .iter()
            .find(|n| fits(n) && n.name() == name)
            .or_else(|| nodes.iter().find(|n| fits(n) && n.name().starts_with(name)))
    }

    /// The middle of the first element named `name` (or starting with it), in its window's
    /// own coordinates (the origin is the window's top-left corner).
    pub fn middle(name: &str) -> Option<(f32, f32)> {
        let nodes = nodes();
        let node = named(&nodes, name, |n| n.depth > 1)?;
        let x = node.frame.origin.x + node.frame.size.width / 2. - node.window.origin.x;
        let top = node.window.origin.y + node.window.size.height;
        let y = top - (node.frame.origin.y + node.frame.size.height / 2.);
        #[allow(clippy::cast_possible_truncation, reason = "points on a screen")]
        Some((x as f32, y as f32))
    }

    /// Gives the keyboard to the first element named `name` (or starting with it).
    pub fn focus(name: &str) -> String {
        let nodes = nodes();
        let Some(node) = named(&nodes, name, |n| n.depth > 1) else {
            return format!("nothing is named {name}");
        };
        // SAFETY: an NSAccessibility element answers this setter (it ignores it when it
        // can't take the focus).
        // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
        let () = unsafe { msg_send![&*node.object, setAccessibilityFocused: true] };
        format!("focused {}", node.role)
    }

    /// Presses the first pressable element named `name` (or starting with it).
    pub fn press(name: &str) -> String {
        let nodes = nodes();
        let Some(node) = named(&nodes, name, |n| n.can_press) else {
            return format!("nothing pressable is named {name}");
        };
        // SAFETY: the element answered that it allows accessibilityPerformPress.
        // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
        let pressed: bool = unsafe { msg_send![&*node.object, accessibilityPerformPress] };
        format!("pressed={pressed} {}", node.role)
    }

    /// Writes the main window's picture to `path`, with the system's own screen capture.
    #[cfg(not(feature = "dev-shots"))]
    pub fn shot(path: &Path) -> String {
        let Some(mtm) = MainThreadMarker::new() else {
            return "not on the main thread".to_owned();
        };
        let app = NSApplication::sharedApplication(mtm);
        let Some(number) = app
            .windows()
            .iter()
            .find(|w| w.isVisible() && w.contentView().is_some())
            .map(|w| w.windowNumber())
        else {
            return "no window".to_owned();
        };
        match std::process::Command::new("/usr/sbin/screencapture")
            .args(["-x", "-o", &format!("-l{number}")])
            .arg(path)
            .status()
        {
            Ok(status) if status.success() => "ok".to_owned(),
            Ok(status) => format!("screencapture: {status}"),
            Err(e) => e.to_string(),
        }
    }
}

#[cfg(not(target_os = "macos"))]
mod platform {
    #[cfg(not(feature = "dev-shots"))]
    use std::path::Path;

    pub fn tree() -> String {
        "the tree is read from outside the app here (atspi_check.py, uia_check)\n".to_owned()
    }

    pub fn press(_name: &str) -> String {
        "press is macOS only".to_owned()
    }

    pub fn focus(_name: &str) -> String {
        "focus is macOS only".to_owned()
    }

    pub fn middle(_name: &str) -> Option<(f32, f32)> {
        None
    }

    #[cfg(not(feature = "dev-shots"))]
    pub fn shot(_path: &Path) -> String {
        "shot needs the dev-shots feature here".to_owned()
    }
}
