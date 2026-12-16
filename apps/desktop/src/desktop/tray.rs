//! The menu bar icon (DT-5, NSH's tray): the feather, the unread count beside it, a tooltip,
//! and a menu with Open Songbird, New chat and Quit; while a call goes on on another of this
//! account's devices, "Switch call here" heads it (D-0319). While it shows, closing the main window
//! keeps Songbird running there, so messages and calls still notify.
//!
//! macOS draws it with AppKit's NSStatusItem (GPUI has no tray); Windows puts Songbird's icon
//! in the notification area with the `tray-icon` crate, the unread count in its tooltip.
//! Linux has none (see [`OFFERED`]).

use gpui_kit::{App, Global, Subscription};

use crate::core::model::{core, model};

/// What the icon's menu asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pick {
    /// Open Songbird: the main window, in front.
    #[cfg_attr(
        not(any(target_os = "macos", target_os = "windows", feature = "dev-tls")),
        expect(
            dead_code,
            reason = "Linux has no tray menu to open from (see OFFERED)"
        )
    )]
    Open,
    /// New chat: the main window, with New chat open.
    #[cfg_attr(
        not(any(target_os = "macos", target_os = "windows", feature = "dev-tls")),
        expect(
            dead_code,
            reason = "Linux has no tray menu to open from (see OFFERED)"
        )
    )]
    NewChat,
    /// Switch call here: the call going on on another of this account's devices carries on
    /// here, in the main window.
    #[cfg_attr(
        not(any(target_os = "macos", target_os = "windows", feature = "dev-tls")),
        expect(
            dead_code,
            reason = "Linux has no tray menu to switch from (see OFFERED)"
        )
    )]
    Switch,
    /// Quit Songbird.
    #[cfg_attr(
        not(any(target_os = "macos", target_os = "windows")),
        expect(
            dead_code,
            reason = "Linux has no tray menu to quit from (see OFFERED)"
        )
    )]
    Quit,
}

/// Whether this system has a menu bar or tray icon at all; the Desktop settings page shows
/// its switch only then.
///
/// Not on Linux: stock GNOME, the most common desktop, shows no tray icons at all (a
/// StatusNotifierItem needs a shell extension the person installs), so closing the window
/// "to the tray" there would leave Songbird running where nobody can see or reach it. Other
/// desktops' trays would also need GTK (libappindicator) in the app, which Songbird doesn't
/// carry. Closing the window quits on Linux, as an app without a tray should.
pub const OFFERED: bool = cfg!(any(target_os = "macos", target_os = "windows"));

struct Tray {
    icon: Option<imp::Icon>,
    count: u32,
    /// What the menu's "Switch call here" says, while it shows.
    switch: Option<String>,
    _subscriptions: Vec<Subscription>,
}

impl Global for Tray {}

pub fn install(cx: &mut App) {
    let model = model(cx);
    let subscriptions = vec![
        cx.observe(&model, |_, cx| {
            follow_count(cx);
            follow_switch(cx);
        }),
        crate::lock::observe(cx, |cx| {
            follow_count(cx);
            follow_switch(cx);
        }),
    ];
    cx.set_global(Tray {
        icon: None,
        count: 0,
        switch: None,
        _subscriptions: subscriptions,
    });
    let (picks, mut heard) = tokio::sync::mpsc::unbounded_channel();
    cx.set_global(Picks(picks));
    cx.spawn(async move |cx| {
        while let Some(pick) = heard.recv().await {
            cx.update(|cx| picked(pick, cx));
        }
    })
    .detach();
    apply(cx);
}

/// Where a press on the icon's menu is sent.
struct Picks(tokio::sync::mpsc::UnboundedSender<Pick>);

impl Global for Picks {}

/// Shows the icon or takes it away, as the Desktop settings say.
pub fn apply(cx: &mut App) {
    let wanted = OFFERED && super::shell::prefs(cx).tray;
    let shown = cx.global::<Tray>().icon.is_some();
    if wanted && !shown {
        let picks = cx.global::<Picks>().0.clone();
        let icon = imp::Icon::new(picks);
        let tray = cx.global_mut::<Tray>();
        tray.icon = icon;
        tray.count = u32::MAX;
        tray.switch = Some(String::new());
        follow_count(cx);
        follow_switch(cx);
    } else if !wanted && shown {
        cx.global_mut::<Tray>().icon = None;
    }
}

/// Whether the icon is in the menu bar now.
pub fn is_shown(cx: &App) -> bool {
    cx.global::<Tray>().icon.is_some()
}

/// The unread count beside the feather, and the tooltip, follow the chats. While the app is
/// locked the icon shows no count: how many are waiting is the app's to say (PHX-M6).
fn follow_count(cx: &mut App) {
    let count = if crate::lock::is_locked(cx) {
        0
    } else {
        core(cx).badge()
    };
    let tray = cx.global_mut::<Tray>();
    if tray.count == count {
        return;
    }
    tray.count = count;
    if let Some(icon) = &tray.icon {
        icon.show_count(count, &tooltip(count));
    }
}

/// The menu's "Switch call here" follows the calls going on on this account's other devices.
/// Not while the app is locked: that a call goes on is the app's to say.
fn follow_switch(cx: &mut App) {
    let words = if crate::lock::is_locked(cx) {
        None
    } else {
        model(cx).read(cx).elsewhere.as_ref().map(|live| {
            if live.device_name.is_empty() {
                "Switch call here".to_owned()
            } else {
                format!("Switch call here from {}", live.device_name)
            }
        })
    };
    let tray = cx.global_mut::<Tray>();
    if tray.switch == words {
        return;
    }
    tray.switch.clone_from(&words);
    if let Some(icon) = &tray.icon {
        icon.show_switch(words.as_deref());
    }
}

/// The icon's tooltip: "Songbird", with the unread count when there is one.
#[must_use]
pub fn tooltip(count: u32) -> String {
    match count {
        0 => "Songbird".to_owned(),
        1 => "Songbird · 1 unread message".to_owned(),
        n => format!("Songbird · {n} unread messages"),
    }
}

/// A press on the icon's menu.
pub fn picked(pick: Pick, cx: &mut App) {
    match pick {
        Pick::Open => super::shell::show_main_window(cx),
        Pick::NewChat => super::shell::in_main_window(cx, |window, cx| {
            cx.activate(true);
            crate::chats::new_chat(window, cx);
        }),
        Pick::Switch => {
            super::shell::show_main_window(cx);
            crate::calls::switch_here(cx);
        }
        Pick::Quit => cx.quit(),
    }
}

/// What the development driver's `state` says.
#[cfg(feature = "dev-tls")]
pub fn describe(cx: &App) -> String {
    let tray = cx.global::<Tray>();
    match &tray.icon {
        Some(icon) => format!(
            "tray=shown title={:?} tooltip={:?} switch={:?}",
            icon.title(),
            icon.tooltip(),
            tray.switch,
        ),
        None => "tray=hidden".to_owned(),
    }
}

#[cfg(target_os = "macos")]
#[allow(
    unsafe_code,
    reason = "the status item's menu calls an Objective-C object of our own; objc2 marks the class definition and the target setters unsafe"
)]
mod imp {
    use objc2::rc::Retained;
    use objc2::runtime::{AnyObject, NSObject};
    use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel};
    use objc2_app_kit::{
        NSCellImagePosition, NSImage, NSMenu, NSMenuItem, NSStatusBar, NSStatusItem,
        NSVariableStatusItemLength,
    };
    use objc2_foundation::{NSData, NSSize, NSString};
    use tokio::sync::mpsc::UnboundedSender;

    use super::Pick;

    /// The feather (NSH's `Icon::Feather`), drawn black: the menu bar tints a template image.
    const FEATHER: &str = include_str!("../../assets/icons/feather.svg");

    pub struct Ivars {
        picks: UnboundedSender<Pick>,
    }

    define_class!(
        // SAFETY: NSObject has no subclassing requirements and `MenuTarget` has no Drop.
        #[unsafe(super(NSObject))]
        #[thread_kind = MainThreadOnly]
        #[ivars = Ivars]
        struct MenuTarget;

        impl MenuTarget {
            #[unsafe(method(openSongbird:))]
            fn open(&self, _sender: Option<&AnyObject>) {
                let _sent = self.ivars().picks.send(Pick::Open);
            }

            #[unsafe(method(newChat:))]
            fn new_chat(&self, _sender: Option<&AnyObject>) {
                let _sent = self.ivars().picks.send(Pick::NewChat);
            }

            #[unsafe(method(switchCall:))]
            fn switch(&self, _sender: Option<&AnyObject>) {
                let _sent = self.ivars().picks.send(Pick::Switch);
            }

            #[unsafe(method(quitSongbird:))]
            fn quit(&self, _sender: Option<&AnyObject>) {
                let _sent = self.ivars().picks.send(Pick::Quit);
            }
        }
    );

    /// The status item, while it shows; it leaves the menu bar when dropped.
    pub struct Icon {
        item: Retained<NSStatusItem>,
        switch: Retained<NSMenuItem>,
        _target: Retained<MenuTarget>,
    }

    impl Icon {
        pub fn new(picks: UnboundedSender<Pick>) -> Option<Self> {
            let mtm = MainThreadMarker::new()?;
            let target = mtm.alloc::<MenuTarget>().set_ivars(Ivars { picks });
            // SAFETY: NSObject's `init` is its designated initializer.
            // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
            let target: Retained<MenuTarget> = unsafe { msg_send![super(target), init] };
            let item =
                NSStatusBar::systemStatusBar().statusItemWithLength(NSVariableStatusItemLength);
            if let Some(button) = item.button(mtm) {
                let svg = FEATHER.replace("currentColor", "#000");
                let data = NSData::with_bytes(svg.as_bytes());
                let image = NSImage::initWithData(objc2::AnyThread::alloc(), &data).or_else(|| {
                    NSImage::imageWithSystemSymbolName_accessibilityDescription(
                        &NSString::from_str("bird"),
                        Some(&NSString::from_str("Songbird")),
                    )
                });
                if let Some(image) = image {
                    image.setSize(NSSize::new(16., 16.));
                    image.setTemplate(true);
                    button.setImage(Some(&image));
                    button.setImagePosition(NSCellImagePosition::ImageLeading);
                }
                button.setToolTip(Some(&NSString::from_str("Songbird")));
            }
            let menu = NSMenu::new(mtm);
            let entry = |title: &str, action| {
                // SAFETY: the action names a method `MenuTarget` defines, and the target
                // lives as long as the item (both are kept in `Icon`).
                // nosemgrep: rust.lang.security.unsafe-usage.unsafe-usage
                unsafe {
                    let entry = NSMenuItem::initWithTitle_action_keyEquivalent(
                        mtm.alloc::<NSMenuItem>(),
                        &NSString::from_str(title),
                        Some(action),
                        &NSString::from_str(""),
                    );
                    entry.setTarget(Some(&target));
                    entry
                }
            };
            let switch = entry("Switch call here", sel!(switchCall:));
            switch.setHidden(true);
            menu.addItem(&switch);
            menu.addItem(&entry("Open Songbird", sel!(openSongbird:)));
            menu.addItem(&entry("New chat", sel!(newChat:)));
            menu.addItem(&NSMenuItem::separatorItem(mtm));
            menu.addItem(&entry("Quit Songbird", sel!(quitSongbird:)));
            item.setMenu(Some(&menu));
            Some(Self {
                item,
                switch,
                _target: target,
            })
        }

        /// Shows "Switch call here" atop the menu with `words`, or hides it.
        pub fn show_switch(&self, words: Option<&str>) {
            if let Some(words) = words {
                self.switch.setTitle(&NSString::from_str(words));
            }
            self.switch.setHidden(words.is_none());
        }

        /// Shows `count` beside the feather (nothing at 0) and `tooltip`.
        pub fn show_count(&self, count: u32, tooltip: &str) {
            let Some(mtm) = MainThreadMarker::new() else {
                return;
            };
            if let Some(button) = self.item.button(mtm) {
                let title = if count == 0 {
                    String::new()
                } else {
                    count.to_string()
                };
                button.setTitle(&NSString::from_str(&title));
                button.setToolTip(Some(&NSString::from_str(tooltip)));
            }
        }

        #[cfg(feature = "dev-tls")]
        pub fn title(&self) -> String {
            MainThreadMarker::new()
                .and_then(|mtm| self.item.button(mtm))
                .map(|b| b.title().to_string())
                .unwrap_or_default()
        }

        #[cfg(feature = "dev-tls")]
        pub fn tooltip(&self) -> String {
            MainThreadMarker::new()
                .and_then(|mtm| self.item.button(mtm))
                .and_then(|b| b.toolTip())
                .map(|t| t.to_string())
                .unwrap_or_default()
        }
    }

    impl Drop for Icon {
        fn drop(&mut self) {
            NSStatusBar::systemStatusBar().removeStatusItem(&self.item);
        }
    }
}

#[cfg(target_os = "windows")]
mod imp {
    use std::cell::RefCell;
    use std::sync::Arc;

    use tokio::sync::mpsc::UnboundedSender;
    use tray_icon::menu::{IsMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem};
    use tray_icon::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

    use super::Pick;

    /// Songbird's own icon, which the notification area shows in colour, as other apps' are.
    const PICTURE: &[u8] = include_bytes!("../../assets/icon/songbird-512.png");
    /// Its side in pixels: the notification area draws 16 at 100% and 32 at 200%, and Windows
    /// scales 32 down well.
    const SIDE: u32 = 32;

    const OPEN: &str = "open";
    const NEW_CHAT: &str = "new-chat";
    const SWITCH: &str = "switch-call";
    const QUIT: &str = "quit";

    /// The notification-area icon, while it shows; it leaves the notification area when
    /// dropped (`TrayIcon`'s own Drop).
    pub struct Icon {
        tray: TrayIcon,
        tooltip: RefCell<String>,
        menu: Menu,
        switch: MenuItem,
        switch_shown: RefCell<bool>,
    }

    fn picture() -> Option<tray_icon::Icon> {
        let image = image::load_from_memory_with_format(PICTURE, image::ImageFormat::Png)
            .map_err(|e| log::warn!("the tray icon's picture: {e}"))
            .ok()?;
        let rgba = image
            .resize_exact(SIDE, SIDE, image::imageops::FilterType::Lanczos3)
            .into_rgba8();
        tray_icon::Icon::from_rgba(rgba.into_raw(), SIDE, SIDE)
            .map_err(|e| log::warn!("the tray icon's picture: {e}"))
            .ok()
    }

    impl Icon {
        pub fn new(picks: UnboundedSender<Pick>) -> Option<Self> {
            let menu = Menu::new();
            let open = MenuItem::with_id(OPEN, "Open Songbird", true, None);
            let new_chat = MenuItem::with_id(NEW_CHAT, "New chat", true, None);
            let separator = PredefinedMenuItem::separator();
            let quit = MenuItem::with_id(QUIT, "Quit Songbird", true, None);
            let items: [&dyn IsMenuItem; 4] = [&open, &new_chat, &separator, &quit];
            for item in items {
                if let Err(e) = menu.append(item) {
                    log::warn!("the tray icon's menu: {e}");
                    return None;
                }
            }
            // The menu's choices and the icon's clicks come on the main thread, from the
            // notification area's window messages, which GPUI's message loop dispatches; they
            // reach the app through the same channel as macOS's. The click handler can be set
            // once a process (the channel is the same each time the icon comes back).
            let from_menu = picks.clone();
            MenuEvent::set_event_handler(Some(Arc::new(move |event: MenuEvent| {
                let pick = if event.id == OPEN {
                    Pick::Open
                } else if event.id == NEW_CHAT {
                    Pick::NewChat
                } else if event.id == SWITCH {
                    Pick::Switch
                } else if event.id == QUIT {
                    Pick::Quit
                } else {
                    return;
                };
                let _sent = from_menu.send(pick);
            })));
            // As on Windows everywhere: a click on the icon opens the app, a right click its
            // menu.
            TrayIconEvent::set_event_handler(Some(move |event: TrayIconEvent| {
                if let TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                } = event
                {
                    let _sent = picks.send(Pick::Open);
                }
            }));
            let tray = TrayIconBuilder::new()
                .with_icon(picture()?)
                .with_tooltip("Songbird")
                .with_menu(Box::new(menu.clone()))
                .with_menu_on_left_click(false)
                .build()
                .map_err(|e| log::warn!("the tray icon: {e}"))
                .ok()?;
            Some(Self {
                tray,
                tooltip: RefCell::new("Songbird".to_owned()),
                menu,
                switch: MenuItem::with_id(SWITCH, "Switch call here", true, None),
                switch_shown: RefCell::new(false),
            })
        }

        /// Puts "Switch call here" atop the menu with `words`, or takes it away.
        pub fn show_switch(&self, words: Option<&str>) {
            let shown = *self.switch_shown.borrow();
            if let Some(words) = words {
                self.switch.set_text(words);
            }
            let done = match (words.is_some(), shown) {
                (true, false) => self.menu.prepend(&self.switch),
                (false, true) => self.menu.remove(&self.switch),
                _ => Ok(()),
            };
            match done {
                Ok(()) => *self.switch_shown.borrow_mut() = words.is_some(),
                Err(e) => log::warn!("the tray icon's menu: {e}"),
            }
        }

        /// Windows shows no text beside a notification-area icon: the count is in `tooltip`.
        pub fn show_count(&self, _count: u32, tooltip: &str) {
            if let Err(e) = self.tray.set_tooltip(Some(tooltip)) {
                log::warn!("the tray icon's tooltip: {e}");
            }
            tooltip.clone_into(&mut self.tooltip.borrow_mut());
        }

        #[cfg(feature = "dev-tls")]
        pub fn title(&self) -> String {
            String::new()
        }

        #[cfg(feature = "dev-tls")]
        pub fn tooltip(&self) -> String {
            self.tooltip.borrow().clone()
        }
    }
}

#[cfg(not(any(target_os = "macos", target_os = "windows")))]
mod imp {
    use tokio::sync::mpsc::UnboundedSender;

    use super::Pick;

    /// No icon on this system (see [`super::OFFERED`]).
    pub struct Icon;

    impl Icon {
        pub fn new(_picks: UnboundedSender<Pick>) -> Option<Self> {
            None
        }

        pub fn show_count(&self, _count: u32, _tooltip: &str) {}

        pub fn show_switch(&self, _words: Option<&str>) {}

        #[cfg(feature = "dev-tls")]
        pub fn title(&self) -> String {
            String::new()
        }

        #[cfg(feature = "dev-tls")]
        pub fn tooltip(&self) -> String {
            String::new()
        }
    }
}
