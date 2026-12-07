//! The menu bar icon (DT-5, NSH's tray): the feather, the unread count beside it, a tooltip,
//! and a menu with Open Songbird, New chat and Quit. While it shows, closing the main window
//! keeps Songbird running there, so messages and calls still notify.
//!
//! macOS draws it with AppKit's NSStatusItem (GPUI has no tray). Windows' notification area
//! and Linux's StatusNotifierItem have no implementation yet: there the icon isn't offered,
//! and the Desktop settings page shows no switch for it.

use gpui_kit::{App, Global, Subscription};

use crate::core::model::{core, model};

/// What the icon's menu asks for.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pick {
    /// Open Songbird: the main window, in front.
    Open,
    /// New chat: the main window, with New chat open.
    NewChat,
    /// Quit Songbird.
    Quit,
}

/// Whether this system has a menu bar icon at all.
pub const OFFERED: bool = cfg!(target_os = "macos");

struct Tray {
    icon: Option<imp::Icon>,
    count: u32,
    _subscriptions: Vec<Subscription>,
}

impl Global for Tray {}

pub fn install(cx: &mut App) {
    let model = model(cx);
    let subscriptions = vec![cx.observe(&model, |_, cx| follow_count(cx))];
    cx.set_global(Tray { icon: None, count: 0, _subscriptions: subscriptions });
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
        follow_count(cx);
    } else if !wanted && shown {
        cx.global_mut::<Tray>().icon = None;
    }
}

/// Whether the icon is in the menu bar now.
pub fn is_shown(cx: &App) -> bool {
    cx.global::<Tray>().icon.is_some()
}

/// The unread count beside the feather, and the tooltip, follow the chats.
fn follow_count(cx: &mut App) {
    let count = core(cx).badge();
    let tray = cx.global_mut::<Tray>();
    if tray.count == count {
        return;
    }
    tray.count = count;
    if let Some(icon) = &tray.icon {
        icon.show_count(count, &tooltip(count));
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
        Pick::Quit => cx.quit(),
    }
}

/// What the development driver's `state` says.
#[cfg(feature = "dev-tls")]
pub fn describe(cx: &App) -> String {
    let tray = cx.global::<Tray>();
    match &tray.icon {
        Some(icon) => format!("tray=shown title={:?} tooltip={:?}", icon.title(), icon.tooltip()),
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

            #[unsafe(method(quitSongbird:))]
            fn quit(&self, _sender: Option<&AnyObject>) {
                let _sent = self.ivars().picks.send(Pick::Quit);
            }
        }
    );

    /// The status item, while it shows; it leaves the menu bar when dropped.
    pub struct Icon {
        item: Retained<NSStatusItem>,
        _target: Retained<MenuTarget>,
    }

    impl Icon {
        pub fn new(picks: UnboundedSender<Pick>) -> Option<Self> {
            let mtm = MainThreadMarker::new()?;
            let target = mtm.alloc::<MenuTarget>().set_ivars(Ivars { picks });
            // SAFETY: NSObject's `init` is its designated initializer.
            let target: Retained<MenuTarget> = unsafe { msg_send![super(target), init] };
            let item = NSStatusBar::systemStatusBar().statusItemWithLength(NSVariableStatusItemLength);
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
            menu.addItem(&entry("Open Songbird", sel!(openSongbird:)));
            menu.addItem(&entry("New chat", sel!(newChat:)));
            menu.addItem(&NSMenuItem::separatorItem(mtm));
            menu.addItem(&entry("Quit Songbird", sel!(quitSongbird:)));
            item.setMenu(Some(&menu));
            Some(Self { item, _target: target })
        }

        /// Shows `count` beside the feather (nothing at 0) and `tooltip`.
        pub fn show_count(&self, count: u32, tooltip: &str) {
            let Some(mtm) = MainThreadMarker::new() else {
                return;
            };
            if let Some(button) = self.item.button(mtm) {
                let title = if count == 0 { String::new() } else { count.to_string() };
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

#[cfg(not(target_os = "macos"))]
mod imp {
    use tokio::sync::mpsc::UnboundedSender;

    use super::Pick;

    /// No icon on this system (see the module's note).
    pub struct Icon;

    impl Icon {
        pub fn new(_picks: UnboundedSender<Pick>) -> Option<Self> {
            None
        }

        pub fn show_count(&self, _count: u32, _tooltip: &str) {}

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
