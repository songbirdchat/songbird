//! Where the person is (NSH's `nav.rs`): the destination, the open chat, the pages pushed
//! over the conversation pane, and the info pane.
//!
//! One navigation for the main window. A page is a view its feature built; the shell only
//! keeps the stack and draws its top. Keys name pages so the same page is never pushed twice
//! and a settings row can show which page is open.

use gpui_kit::{AnyView, App, AppContext as _, Context, Entity, Global, SharedString};

use crate::core::model::core;

/// The four destinations of the list pane's bar.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Tab {
    /// The chat list.
    #[default]
    Chats,
    /// The call history.
    Calls,
    /// Spaces and channels.
    Spaces,
    /// The profile and the settings.
    You,
}

impl Tab {
    /// Every destination, in the bar's order.
    pub const ALL: [Tab; 4] = [Tab::Chats, Tab::Calls, Tab::Spaces, Tab::You];

    /// The destination's name.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Tab::Chats => "Chats",
            Tab::Calls => "Calls",
            Tab::Spaces => "Spaces",
            Tab::You => "You",
        }
    }

    /// Its place in the bar, from 0.
    #[must_use]
    pub const fn index(self) -> usize {
        match self {
            Tab::Chats => 0,
            Tab::Calls => 1,
            Tab::Spaces => 2,
            Tab::You => 3,
        }
    }
}

/// A page on the stack or in the info pane.
#[derive(Clone)]
pub struct Page {
    /// Its name: `"privacy"`, `"chat-info:<hex id>"`.
    pub key: SharedString,
    /// The page itself.
    pub view: AnyView,
}

/// Where the person is.
#[derive(Default)]
pub struct Nav {
    /// The destination showing in the list pane.
    pub tab: Tab,
    /// The chat open in the conversation pane.
    pub chat: Option<[u8; 16]>,
    /// The pages pushed over the conversation pane, the last on top.
    pub stack: Vec<Page>,
    /// The page in the info pane (or, in a window too narrow for it, waiting to be pushed).
    pub info: Option<Page>,
    /// Counts the asks to put the keyboard in the chat list's search field (⌘F).
    pub search_focus: u64,
}

impl Nav {
    /// The key of the page on top, if any.
    #[must_use]
    pub fn top(&self) -> Option<&SharedString> {
        self.stack.last().map(|p| &p.key)
    }

    /// Whether `key` is on the stack.
    #[must_use]
    pub fn has(&self, key: &str) -> bool {
        self.stack.iter().any(|p| p.key.as_ref() == key)
    }

    /// The key of the first pushed page: the settings row it was opened from shows as chosen.
    #[must_use]
    pub fn root_key(&self) -> Option<&SharedString> {
        self.stack.first().map(|p| &p.key)
    }
}

struct Shared(Entity<Nav>);

impl Global for Shared {}

/// The navigation's state, for the shell and the lists to observe.
pub fn state(cx: &mut App) -> Entity<Nav> {
    if let Some(shared) = cx.try_global::<Shared>() {
        return shared.0.clone();
    }
    let nav = cx.new(|_| Nav::default());
    cx.set_global(Shared(nav.clone()));
    nav
}

fn change<R>(cx: &mut App, f: impl FnOnce(&mut Nav, &mut Context<Nav>) -> R) -> R {
    state(cx).update(cx, |nav, cx| {
        let out = f(nav, cx);
        cx.notify();
        out
    })
}

/// Pushes `view` as page `key` over the conversation pane. A key already on the stack is
/// brought to the top instead of pushed twice.
pub fn push(key: impl Into<SharedString>, view: impl Into<AnyView>, cx: &mut App) {
    let (key, view) = (key.into(), view.into());
    change(cx, |nav, _| {
        if let Some(at) = nav.stack.iter().position(|p| p.key == key) {
            nav.stack.truncate(at + 1);
        } else {
            nav.stack.push(Page { key, view });
        }
    });
}

/// Replaces every pushed page with `view` as page `key`: a settings row opens its page
/// beside the list, in place of the page that was there.
pub fn show(key: impl Into<SharedString>, view: impl Into<AnyView>, cx: &mut App) {
    let (key, view) = (key.into(), view.into());
    change(cx, |nav, _| {
        nav.stack.clear();
        nav.stack.push(Page { key, view });
    });
}

/// Goes back one page. Answers whether there was one.
pub fn pop(cx: &mut App) -> bool {
    change(cx, |nav, _| nav.stack.pop().is_some())
}

/// Closes every pushed page.
pub fn pop_to_root(cx: &mut App) {
    change(cx, |nav, _| nav.stack.clear());
}

/// Shows a destination with no pages pushed over it: the pages of the one left close, and so
/// does the info pane; choosing the one already showing goes back to its start.
pub fn set_tab(tab: Tab, cx: &mut App) {
    change(cx, |nav, _| {
        if nav.tab != tab {
            nav.tab = tab;
            nav.info = None;
        }
        // Choosing the destination already showing goes back to its start (SH-3).
        nav.stack.clear();
    });
}

/// Opens `chat` in the conversation pane and shows the Chats destination. The core is told
/// which chat is open, so its conversation follows and its notices stay quiet for it.
pub fn open_chat(chat: [u8; 16], cx: &mut App) {
    let changed = change(cx, |nav, _| {
        let changed = nav.chat != Some(chat);
        nav.tab = Tab::Chats;
        nav.stack.clear();
        if changed {
            nav.info = None;
            nav.chat = Some(chat);
        }
        changed
    });
    if changed {
        crate::chat::opened(chat, cx);
    }
}

/// Closes the open chat (Escape in a conversation, or the chat was deleted).
pub fn close_chat(cx: &mut App) {
    let was = change(cx, |nav, _| {
        nav.info = None;
        nav.chat.take()
    });
    if was.is_some() {
        core(cx).close_chat();
    }
}

/// Shows `view` as the info page `key`: in the info pane where it fits, else pushed over the
/// conversation (the shell decides when it draws). The same key again closes it.
pub fn show_info(key: impl Into<SharedString>, view: impl Into<AnyView>, cx: &mut App) {
    let (key, view) = (key.into(), view.into());
    change(cx, |nav, _| {
        if nav.info.as_ref().is_some_and(|p| p.key == key) {
            nav.info = None;
        } else {
            nav.info = Some(Page { key, view });
        }
    });
}

/// Closes the info pane.
pub fn close_info(cx: &mut App) {
    change(cx, |nav, _| nav.info = None);
}

/// Asks the chat list to take the keyboard into its search field.
pub fn focus_search(cx: &mut App) {
    change(cx, |nav, _| {
        nav.tab = Tab::Chats;
        nav.stack.clear();
        nav.search_focus += 1;
    });
}

/// Whether the main window's conversation is out of sight in a window `width` wide: a page is
/// pushed over it, another destination shows, or the info page covers it where it has no
/// pane of its own.
pub fn conversation_covered(width: f32, cx: &App) -> bool {
    let Some(shared) = cx.try_global::<Shared>() else {
        return false;
    };
    let nav = shared.0.read(cx);
    !nav.stack.is_empty()
        || nav.tab != Tab::Chats
        || (nav.info.is_some() && !crate::design::info_fits(width))
}

/// Goes back from what covers the conversation pane, as Escape does: the page on top, else
/// the info page drawn over the conversation in a window `width` wide. Answers whether there
/// was one.
pub fn escape(width: f32, cx: &mut App) -> bool {
    change(cx, |nav, _| {
        if nav.stack.pop().is_some() {
            true
        } else if nav.info.is_some() && !crate::design::info_fits(width) {
            nav.info = None;
            true
        } else {
            false
        }
    })
}

/// The chat open now.
pub fn current_chat(cx: &mut App) -> Option<[u8; 16]> {
    state(cx).read(cx).chat
}

/// An id as a page key's suffix.
#[must_use]
pub fn hex(id: &[u8; 16]) -> String {
    id.iter().map(|b| format!("{b:02x}")).collect()
}
