//! The keyboard shortcuts (DT-2): NSH's table. A key is written NSH's way ("mod+shift+u",
//! where `mod` is ⌘ on macOS and Ctrl elsewhere, and `ctrl` is the real Control key on every
//! system), so the cheat sheet, the palette and the menus print the same keys the app binds.
//!
//! D-0248, the platform wins: on macOS and Windows no key of NSH's table is one the system
//! keeps. On Linux Ctrl+Shift+U is the input method's Unicode entry (IBus, GTK), so Mark as
//! read is Ctrl+Shift+R there. The keys every system keeps for itself are bound to what the
//! system means by them, never to anything else: ⌘Q, ⌘H, ⌥⌘H, ⌘W, ⌘M and ⌃⌘F on macOS, F11
//! elsewhere (Alt+F4 and Ctrl+Q stay the window manager's).

use gpui_kit::{App, KeyBinding, actions};

actions!(
    songbird,
    [
        JumpTo,
        SearchChats,
        NewChat,
        NewGroup,
        MarkRead,
        ArchiveChat,
        MuteChat,
        DeleteChat,
        NextChat,
        PreviousChat,
        ShowChats,
        ShowCalls,
        ShowSpaces,
        ShowYou,
        OpenSettings,
        ShowShortcuts,
        PopOutChat,
        OpenHelp,
        ServiceStatus,
        AboutSongbird,
        HideSongbird,
        HideOthers,
        ShowAll,
        Quit,
        CloseWindow,
        MinimizeWindow,
        ZoomWindow,
        ToggleFullScreen,
    ]
);

/// What a shortcut, a menu item or a palette action runs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    /// Opens the ⌘K palette, or closes it.
    JumpTo,
    /// Puts the keyboard in the chat list's search field.
    SearchChats,
    /// Opens New chat.
    NewChat,
    /// Opens New group.
    NewGroup,
    /// Marks the chat in front read, or unread when nothing in it is.
    MarkRead,
    /// Archives the chat in front, or brings it back from the archive.
    Archive,
    /// Mutes the chat in front, or unmutes it.
    Mute,
    /// Asks to delete the chat in front.
    Delete,
    /// Opens the next chat of the inbox.
    NextChat,
    /// Opens the chat before.
    PreviousChat,
    /// Shows the Chats destination.
    Chats,
    /// Shows the Calls destination.
    Calls,
    /// Shows the Spaces destination.
    Spaces,
    /// Shows the You destination.
    You,
    /// Shows the settings (the You destination).
    Settings,
    /// Opens the cheat sheet, or closes it when it is on top.
    Shortcuts,
    /// Opens the open chat in a window of its own.
    PopOut,
    /// Opens Help and feedback.
    Help,
}

/// The cheat sheet's groups, in its order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Group {
    /// Chats.
    Chats,
    /// Navigation.
    Navigation,
    /// Help.
    Help,
}

impl Group {
    /// Every group, in the cheat sheet's order.
    pub const ALL: [Group; 3] = [Group::Chats, Group::Navigation, Group::Help];

    /// The group's title.
    #[must_use]
    pub const fn title(self) -> &'static str {
        match self {
            Group::Chats => "Chats",
            Group::Navigation => "Navigation",
            Group::Help => "Help",
        }
    }
}

/// A line of the cheat sheet: what it does, its keys, and the command they run (`None` for a
/// key a screen owns: Enter in the composer, Escape).
#[derive(Debug, Clone, Copy)]
pub struct Shortcut {
    /// What the keys do.
    pub label: &'static str,
    /// The keys, NSH's way; more than one when either does it.
    pub keys: &'static [&'static str],
    /// The cheat sheet's group.
    pub group: Group,
    /// What they run.
    pub command: Option<Command>,
}

/// Mark as read's key: Ctrl+Shift+U is the Unicode entry of Linux's input methods.
const MARK_READ: &str = if cfg!(target_os = "linux") {
    "mod+shift+r"
} else {
    "mod+shift+u"
};

const fn bound(
    label: &'static str,
    keys: &'static [&'static str],
    group: Group,
    command: Command,
) -> Shortcut {
    Shortcut {
        label,
        keys,
        group,
        command: Some(command),
    }
}

const fn shown(label: &'static str, keys: &'static [&'static str], group: Group) -> Shortcut {
    Shortcut {
        label,
        keys,
        group,
        command: None,
    }
}

/// Every shortcut, in the cheat sheet's order.
pub const SHORTCUTS: [Shortcut; 19] = [
    bound(
        "Jump to a chat, person or setting",
        &["mod+k"],
        Group::Chats,
        Command::JumpTo,
    ),
    bound(
        "Search chats",
        &["mod+f"],
        Group::Chats,
        Command::SearchChats,
    ),
    bound("New chat", &["mod+n"], Group::Chats, Command::NewChat),
    bound(
        "New group",
        &["mod+shift+n"],
        Group::Chats,
        Command::NewGroup,
    ),
    bound(
        "Mark as read or unread",
        &[MARK_READ],
        Group::Chats,
        Command::MarkRead,
    ),
    bound("Archive chat", &["mod+e"], Group::Chats, Command::Archive),
    bound("Mute chat", &["mod+shift+m"], Group::Chats, Command::Mute),
    bound(
        "Delete chat",
        &["mod+backspace"],
        Group::Chats,
        Command::Delete,
    ),
    shown("Send a message", &["enter"], Group::Chats),
    shown("New line in a message", &["shift+enter"], Group::Chats),
    bound(
        "Next chat",
        &["mod+]", "ctrl+tab"],
        Group::Navigation,
        Command::NextChat,
    ),
    bound(
        "Previous chat",
        &["mod+[", "ctrl+shift+tab"],
        Group::Navigation,
        Command::PreviousChat,
    ),
    bound("Chats", &["mod+1"], Group::Navigation, Command::Chats),
    bound("Calls", &["mod+2"], Group::Navigation, Command::Calls),
    bound("Spaces", &["mod+3"], Group::Navigation, Command::Spaces),
    bound("You", &["mod+4"], Group::Navigation, Command::You),
    bound("Settings", &["mod+,"], Group::Navigation, Command::Settings),
    bound(
        "Keyboard shortcuts",
        &["mod+/"],
        Group::Help,
        Command::Shortcuts,
    ),
    shown(
        "Close this list, a sheet or a menu",
        &["escape"],
        Group::Help,
    ),
];

/// The first key of `command`, NSH's way: what a menu and the palette print beside it.
#[must_use]
pub fn key_of(command: Command) -> Option<&'static str> {
    SHORTCUTS
        .iter()
        .find(|s| s.command == Some(command))
        .and_then(|s| s.keys.first().copied())
}

/// A key written NSH's way as GPUI writes it: "mod+shift+u" is "cmd-shift-u" on macOS and
/// "ctrl-shift-u" elsewhere.
#[must_use]
pub fn keystroke(keys: &str) -> String {
    let modifier = if cfg!(target_os = "macos") {
        "cmd"
    } else {
        "ctrl"
    };
    keys.split('+')
        .map(|part| if part == "mod" { modifier } else { part })
        .collect::<Vec<_>>()
        .join("-")
}

fn binding(keys: &'static str, command: Command, context: Option<&str>) -> KeyBinding {
    match command {
        Command::JumpTo => KeyBinding::new(keys, JumpTo, context),
        Command::SearchChats => KeyBinding::new(keys, SearchChats, context),
        Command::NewChat => KeyBinding::new(keys, NewChat, context),
        Command::NewGroup => KeyBinding::new(keys, NewGroup, context),
        Command::MarkRead => KeyBinding::new(keys, MarkRead, context),
        Command::Archive => KeyBinding::new(keys, ArchiveChat, context),
        Command::Mute => KeyBinding::new(keys, MuteChat, context),
        Command::Delete => KeyBinding::new(keys, DeleteChat, context),
        Command::NextChat => KeyBinding::new(keys, NextChat, context),
        Command::PreviousChat => KeyBinding::new(keys, PreviousChat, context),
        Command::Chats => KeyBinding::new(keys, ShowChats, context),
        Command::Calls => KeyBinding::new(keys, ShowCalls, context),
        Command::Spaces => KeyBinding::new(keys, ShowSpaces, context),
        Command::You => KeyBinding::new(keys, ShowYou, context),
        Command::Settings => KeyBinding::new(keys, OpenSettings, context),
        Command::Shortcuts => KeyBinding::new(keys, ShowShortcuts, context),
        Command::PopOut => KeyBinding::new(keys, PopOutChat, context),
        Command::Help => KeyBinding::new(keys, OpenHelp, context),
    }
}

/// Binds every shortcut. A text field binds some of the same keys for itself (⌘F, ⌘], ⌘[):
/// the app's are bound again inside a field, after the field's own, so they work while
/// typing. Call after `gpui_kit::init`.
pub fn bind(cx: &mut App) {
    let mut bindings = Vec::new();
    for context in [None, Some("Input")] {
        for shortcut in SHORTCUTS {
            let Some(command) = shortcut.command else {
                continue;
            };
            // In a text field ⌘⌫ deletes to the line's start: the field keeps it.
            if context.is_some() && command == Command::Delete {
                continue;
            }
            for keys in shortcut.keys {
                // A binding keeps its keys for as long as the app runs.
                let keys: &'static str = Box::leak(keystroke(keys).into_boxed_str());
                bindings.push(binding(keys, command, context));
            }
        }
    }
    // The keys the system means something by.
    #[cfg(target_os = "macos")]
    bindings.extend([
        KeyBinding::new("cmd-q", Quit, None),
        KeyBinding::new("cmd-h", HideSongbird, None),
        KeyBinding::new("alt-cmd-h", HideOthers, None),
        KeyBinding::new("cmd-w", CloseWindow, None),
        KeyBinding::new("cmd-m", MinimizeWindow, None),
        KeyBinding::new("ctrl-cmd-f", ToggleFullScreen, None),
    ]);
    #[cfg(not(target_os = "macos"))]
    bindings.push(KeyBinding::new("f11", ToggleFullScreen, None));
    cx.bind_keys(bindings);
}

/// The chat after `current` in `ids` (or before it), going round; with none open, the first
/// going forward and the last going back.
#[must_use]
pub fn cycle(ids: &[[u8; 16]], current: Option<[u8; 16]>, forward: bool) -> Option<[u8; 16]> {
    let len = ids.len();
    if len == 0 {
        return None;
    }
    let at = current.and_then(|c| ids.iter().position(|id| *id == c));
    let next = match (at, forward) {
        (Some(at), true) => (at + 1) % len,
        (Some(at), false) => (at + len - 1) % len,
        (None, true) => 0,
        (None, false) => len - 1,
    };
    ids.get(next).copied()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_are_written_as_gpui_reads_them() {
        let modifier = if cfg!(target_os = "macos") {
            "cmd"
        } else {
            "ctrl"
        };
        assert_eq!(keystroke("mod+k"), format!("{modifier}-k"));
        assert_eq!(keystroke("mod+shift+u"), format!("{modifier}-shift-u"));
        assert_eq!(keystroke("ctrl+shift+tab"), "ctrl-shift-tab");
        assert_eq!(keystroke("mod+]"), format!("{modifier}-]"));
    }

    #[test]
    fn every_bound_key_parses_and_none_is_bound_twice() {
        let mut seen = Vec::new();
        for shortcut in SHORTCUTS {
            if shortcut.command.is_none() {
                continue;
            }
            for keys in shortcut.keys {
                // GPUI parses only text that lives as long as the app; a test may leak it.
                let written: &'static str = keystroke(keys).leak();
                assert!(gpui_kit::Keystroke::parse(written).is_ok(), "{written}");
                assert!(!seen.contains(&written), "{written} is bound twice");
                seen.push(written);
            }
        }
    }

    #[test]
    fn no_key_is_one_the_system_keeps() {
        let kept: &[&str] = if cfg!(target_os = "macos") {
            &[
                "cmd-q",
                "cmd-h",
                "alt-cmd-h",
                "cmd-w",
                "cmd-m",
                "ctrl-cmd-f",
                "cmd-space",
                "cmd-tab",
            ]
        } else if cfg!(target_os = "linux") {
            &["ctrl-q", "alt-f4", "f11", "ctrl-shift-u", "alt-tab"]
        } else {
            &["ctrl-q", "alt-f4", "f11", "alt-tab", "ctrl-escape"]
        };
        for shortcut in SHORTCUTS.iter().filter(|s| s.command.is_some()) {
            for keys in shortcut.keys {
                assert!(!kept.contains(&keystroke(keys).as_str()), "{keys}");
            }
        }
    }

    #[test]
    fn next_and_previous_go_round() {
        let ids = [[1; 16], [2; 16], [3; 16]];
        assert_eq!(cycle(&ids, None, true), Some([1; 16]));
        assert_eq!(cycle(&ids, None, false), Some([3; 16]));
        assert_eq!(cycle(&ids, Some([3; 16]), true), Some([1; 16]));
        assert_eq!(cycle(&ids, Some([1; 16]), false), Some([3; 16]));
        assert_eq!(cycle(&ids, Some([2; 16]), true), Some([3; 16]));
        assert_eq!(cycle(&ids, Some([9; 16]), true), Some([1; 16]));
        assert_eq!(cycle(&[], None, true), None);
    }
}
