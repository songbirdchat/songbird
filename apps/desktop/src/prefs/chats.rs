//! Chats (SET-12): the wallpaper with a preview, animations, the six default reactions, how
//! chats behave on this computer, and the whole history: its backup, an export, archiving or
//! clearing everything.
//!
//! Who acts on each: the conversation draws the wallpaper and reads "Enter is send", the
//! core keeps archived chats archived, and asks the app to save received media, which the
//! media area writes to the Pictures folder. My stickers (D-0333) has its own page: the packs
//! added and the packs being made.

use std::path::{Path, PathBuf};

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{
    AnyElement, AnyView, App, Context, Div, Entity, Role, SharedString, Subscription, Window, div,
    prelude::*, px,
};
use songbird_design_tokens as dt;
use songbird_session::{CoreError, Settings, ThemeChoice};

use super::parts::{account_id, change, column, matches, settings, simple, switch_row};
use crate::core::model::{model, send};
use crate::design::{
    INSET_AVATAR, INSET_TILE, Icon, Look, avatar, c, card, empty_state, footnote, group, look,
    overlay, ring, row, search_field, section_title, text, toast,
};

/// The 32 emoji a default reaction can be.
const EMOJI: [&str; 32] = [
    "👍", "❤️", "😂", "😮", "😢", "🙏", "🔥", "🎉", "👏", "😍", "🤔", "😅", "👀", "💯", "✅", "🙌",
    "😊", "🥰", "😎", "🤣", "😭", "😡", "🤝", "💪", "🌻", "☕", "🍕", "🐦", "⭐", "💚", "👌", "🫶",
];

/// How many default reactions there are.
const SLOTS: usize = 6;

pub(super) fn page(cx: &mut App) -> AnyView {
    simple("chats-settings", "Chats", body, cx)
}

fn body(l: Look, _window: &mut Window, cx: &mut App) -> Div {
    let s = settings(cx);
    let send_key = if cfg!(target_os = "macos") {
        "Enter sends your message and Shift+Enter starts a new line. Turned off, Enter starts a new line and ⌘Enter sends."
    } else {
        "Enter sends your message and Shift+Enter starts a new line. Turned off, Enter starts a new line and Ctrl+Enter sends."
    };
    column()
        .child(section_title("Theme and wallpaper", l))
        .child(wallpaper(&s, l))
        .when(s.theme == ThemeChoice::HighContrast, |el| {
            el.child(footnote("High contrast keeps the chat background plain. Your wallpaper comes back with another theme.", l))
        })
        .child(div().pt_4().child(group(
            [switch_row(
                "animations",
                "Animations",
                "Animate emoji, stickers and reactions, and move the app's own parts.",
                None,
                s.animations,
                |s, on| s.animations = on,
            )],
            INSET_TILE,
            l,
        )))
        .child(section_title("Default reactions", l))
        .child(reactions(&s, l))
        .child(footnote("Choose one to replace it. These show first when you react to a message, on all your devices.", l))
        .child(section_title("Chat settings", l))
        .child(group(
            [
                row("my-stickers", "My stickers")
                    .subtitle("Packs you added and packs you make.")
                    .tile(Icon::Sticker)
                    .chevron()
                    .on_click(|_, window, cx| crate::rich::my_stickers(window, cx))
                    .into_any_element(),
                row("chat-lists", "Chat lists")
                    .subtitle("Your own lists beside All at the top of Chats.")
                    .tile(Icon::Layers)
                    .chevron()
                    .on_click(|_, window, cx| super::lists::open(window, cx))
                    .into_any_element(),
                switch_row("enter-sends", "Enter is send", send_key, Some(Icon::Keyboard), s.enter_sends, |s, on| {
                    s.enter_sends = on;
                }),
                {
                    // On this computer only: kept with the app's emoji preferences.
                    let on = crate::rich::replaces_text_with_emoji(cx);
                    row("replace-emoji", "Replace text with emoji")
                        .subtitle("Typed :) and <3 become emoji as you write. Backspace right after brings the text back. On this computer.")
                        .tile(Icon::Smile)
                        .switch(on)
                        .on_click(move |_, _, cx| {
                            let next = if on {
                                crate::rich::ReplaceText::Off
                            } else {
                                crate::rich::ReplaceText::On
                            };
                            crate::rich::set_replace_text_with_emoji(next, cx);
                        })
                        .into_any_element()
                },
                switch_row(
                    "keep-archived",
                    "Keep chats archived",
                    "Archived chats stay archived when a new message arrives.",
                    Some(Icon::Archive),
                    s.keep_archived,
                    |s, on| s.keep_archived = on,
                ),
                switch_row(
                    "save-to-photos",
                    "Save to Pictures",
                    "Save photos and videos you receive to the Songbird folder in Pictures. Never from locked or disappearing chats.",
                    Some(Icon::Image),
                    s.save_to_photos,
                    |s, on| s.save_to_photos = on,
                ),
            ],
            INSET_TILE,
            l,
        ))
        .child(section_title("Chat history", l))
        .child(group(
            [
                row("chat-backup", "Chat backup")
                    .tile(Icon::Cloud)
                    .chevron()
                    .on_click(|_, window, cx| crate::backups::open(window, cx))
                    .into_any_element(),
                row("export-chat", "Export chat")
                    .subtitle("A chat's messages as a text file on this computer.")
                    .tile(Icon::Share)
                    .chevron()
                    .on_click(|_, window, cx| export_sheet(window, cx))
                    .into_any_element(),
                row("archive-all", "Archive all chats")
                    .tile(Icon::Archive)
                    .on_click(|_, window, cx| {
                        overlay::ask_first(
                            "Archive all chats?",
                            "You can find them in Archived at the top of Chats.",
                            "Archive all",
                            window,
                            cx,
                            |_, cx| {
                                send(
                                    cx,
                                    |core| async move { core.archive_all().await },
                                    |answer: Result<(), CoreError>, cx| match answer {
                                        Ok(()) => toast::show("All chats archived", cx),
                                        Err(e) => toast::show(e.to_string(), cx),
                                    },
                                );
                            },
                        );
                    })
                    .into_any_element(),
                row("clear-all", "Clear all chats")
                    .tile(Icon::Trash)
                    .danger()
                    .on_click(|_, window, cx| {
                        overlay::confirm(
                            "Clear all chats?",
                            "Every message is deleted from this computer. Your chats stay in the list, empty. This can't be undone.",
                            "Clear all",
                            window,
                            cx,
                            |_, cx| {
                                send(
                                    cx,
                                    |core| async move { core.clear_all().await },
                                    |answer: Result<(), CoreError>, cx| match answer {
                                        Ok(()) => toast::show("All chats cleared", cx),
                                        Err(e) => toast::show(e.to_string(), cx),
                                    },
                                );
                            },
                        );
                    })
                    .into_any_element(),
            ],
            INSET_TILE,
            l,
        ))
}

/// The wallpaper in use: the last one when a newer app chose one this app doesn't know.
fn chosen_wallpaper(s: &Settings) -> usize {
    usize::from(s.chat_wallpaper).min(dt::WALLPAPERS.len() - 1)
}

/// Two bubbles on the chosen wallpaper, and the nine to choose from.
fn wallpaper(s: &Settings, l: Look) -> Div {
    let chosen = chosen_wallpaper(s);
    let plain = s.theme == ThemeChoice::HighContrast;
    let tint = if plain {
        None
    } else {
        dt::WALLPAPERS.get(chosen).and_then(|w| w.tint(l.p))
    };
    let name = dt::WALLPAPERS.get(chosen).map_or("Default", |w| w.name);
    let bubble = |words: &'static str, mine: bool| {
        let (fill, ink) = if mine {
            (l.p.bubble_out, l.p.bubble_out_foreground)
        } else {
            (l.p.bubble_in, l.p.bubble_in_foreground)
        };
        div().flex().when(mine, |el| el.justify_end()).child(
            div()
                .px_3()
                .py_2()
                .rounded(px(l.r.bubble))
                .bg(c(fill))
                .child(text(words, dt::font::BODY_DESKTOP, 20., ink)),
        )
    };
    let preview = div()
        .id("wallpaper-preview")
        .role(Role::Image)
        .aria_label(SharedString::from(format!("Preview, {name} wallpaper")))
        .relative()
        .bg(c(l.p.chat_bg))
        .when_some(tint, |el, tint| {
            el.child(div().absolute().inset_0().bg(c(tint)))
        })
        .child(
            div()
                .relative()
                .p_4()
                .flex()
                .flex_col()
                .gap_2()
                .child(bubble("Are we still on for Saturday? 🌻", false))
                .child(bubble("Yes! I'll bring the cake 🎂", true)),
        );
    let count = dt::WALLPAPERS.len();
    let swatches = dt::WALLPAPERS.iter().enumerate().map(move |(i, w)| {
        let hue = w
            .avatar
            .and_then(|n| l.p.get(&format!("avatar-{n}")))
            .unwrap_or(l.p.chat_bg);
        let picked = i == chosen;
        let at = u8::try_from(i).unwrap_or(0);
        div()
            .id(("wallpaper", i))
            .role(Role::ListBoxOption)
            .aria_label(SharedString::from(format!("{} wallpaper", w.name)))
            .aria_selected(picked)
            .aria_position_in_set(i + 1)
            .aria_size_of_set(count)
            .focusable()
            .tab_stop(true)
            .cursor_pointer()
            .flex_none()
            .p(px(3.))
            .rounded_full()
            .border_2()
            .border_color(c(if picked { l.p.primary } else { l.p.card }))
            .hover(|s| s.opacity(0.85))
            .focus_visible(move |s| s.shadow(ring(l)))
            .on_click(move |_, _, cx| change(cx, move |s| s.chat_wallpaper = at))
            .child(
                div()
                    .size(px(28.))
                    .rounded_full()
                    .bg(c(hue))
                    .border_1()
                    .border_color(c(l.p.border))
                    .flex()
                    .items_center()
                    .justify_center()
                    // The chosen one carries a mark too: not colour alone.
                    .when(picked, |el| {
                        el.child(crate::design::icon(
                            Icon::Check,
                            14.,
                            if w.avatar.is_some() {
                                l.p.primary_foreground
                            } else {
                                l.p.foreground
                            },
                        ))
                    }),
            )
    });
    div().px_4().child(
        div()
            .rounded(px(l.r.card))
            .overflow_hidden()
            .bg(c(l.p.card))
            .when(l.m.card_stroke, |el| {
                el.border_1().border_color(c(l.p.border))
            })
            .child(preview)
            .child(
                div()
                    .id("wallpapers")
                    .role(Role::ListBox)
                    .aria_label("Wallpaper")
                    .p_3()
                    .flex()
                    .flex_wrap()
                    .justify_center()
                    .gap(px(6.))
                    .children(swatches),
            ),
    )
}

/// The reactions the settings hold, six of them whatever an older app left.
fn slots(s: &Settings) -> Vec<String> {
    let mut slots = s.default_reactions.clone();
    slots.resize(SLOTS, String::new());
    slots
}

/// The six default reactions: a press on one opens the choice for it.
fn reactions(s: &Settings, l: Look) -> Div {
    let slots = slots(s);
    div().px_4().child(
        card(l)
            .p_3()
            .flex()
            .flex_wrap()
            .justify_center()
            .gap(px(10.))
            .children(slots.into_iter().enumerate().map(move |(i, emoji)| {
                div()
                    .id(("reaction", i))
                    .role(Role::Button)
                    .aria_label(SharedString::from(format!(
                        "Reaction {}, {emoji}. Change",
                        i + 1
                    )))
                    .focusable()
                    .tab_stop(true)
                    .cursor_pointer()
                    .size(px(46.))
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .rounded(px(l.r.control))
                    .bg(c(l.p.muted))
                    .hover(|s| s.opacity(0.85))
                    .focus_visible(move |s| s.shadow(ring(l)))
                    .on_click(move |_, window, cx| reaction_sheet(i, window, cx))
                    .child(text(emoji, 26., 32., l.p.foreground))
            })),
    )
}

/// The choice of an emoji for one of the six.
struct ReactionChoice {
    slot: usize,
    _model: Subscription,
}

fn reaction_sheet(slot: usize, window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| ReactionChoice {
        slot,
        _model: cx.observe(&model(cx), |_, _, cx| cx.notify()),
    });
    overlay::sheet("Choose a reaction", view.into(), window, cx);
}

impl Render for ReactionChoice {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let current = slots(&settings(cx));
        let slot = self.slot;
        let count = EMOJI.len();
        div()
            .id("reaction-choices")
            .role(Role::ListBox)
            .aria_label("Reactions")
            .px_4()
            .pb_4()
            .flex()
            .flex_wrap()
            .justify_center()
            .gap_2()
            .children(EMOJI.iter().enumerate().map(move |(i, emoji)| {
                let emoji = *emoji;
                let used = current.iter().any(|c| c == emoji);
                div()
                    .id(("reaction-choice", i))
                    .role(Role::ListBoxOption)
                    .aria_label(SharedString::from(format!("Use {emoji}")))
                    .aria_selected(used)
                    .aria_position_in_set(i + 1)
                    .aria_size_of_set(count)
                    .focusable()
                    .tab_stop(true)
                    .cursor_pointer()
                    .size(px(40.))
                    .flex()
                    .flex_none()
                    .items_center()
                    .justify_center()
                    .rounded(px(l.r.control))
                    .when(used, |el| el.bg(c(l.p.accent)))
                    .hover(|s| s.bg(c(l.p.muted)))
                    .focus_visible(move |s| s.shadow(ring(l)))
                    .on_click(move |_, window, cx| {
                        overlay::close_sheet(window, cx);
                        change(cx, move |s| {
                            let mut next = slots(s);
                            if let Some(place) = next.get_mut(slot) {
                                *place = emoji.to_owned();
                            }
                            s.default_reactions = next;
                        });
                    })
                    .child(text(emoji, 24., 30., l.p.foreground))
            }))
    }
}

/// The choice of a chat to export. Locked chats aren't offered: they open only after the
/// device's check, and requests aren't chats yet.
struct ExportChoice {
    query: Entity<InputState>,
    _subscriptions: Vec<Subscription>,
}

fn export_sheet(window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| {
        let query = cx.new(|cx| InputState::new(window, cx).placeholder("Search"));
        let subscriptions = vec![
            cx.subscribe(&query, |_: &mut ExportChoice, _, event: &InputEvent, cx| {
                if matches!(event, InputEvent::Change) {
                    cx.notify();
                }
            }),
            cx.observe(&model(cx), |_, _, cx| cx.notify()),
        ];
        ExportChoice {
            query,
            _subscriptions: subscriptions,
        }
    });
    overlay::sheet("Export chat", view.into(), window, cx);
}

impl Render for ExportChoice {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let query = self.query.read(cx).value().trim().to_owned();
        let chats: Vec<([u8; 16], String)> = model(cx)
            .read(cx)
            .chats
            .iter()
            .filter(|c| !c.locked && !c.request)
            .map(|c| (c.id, c.title.clone()))
            .collect();
        if chats.is_empty() {
            return div().child(empty_state(
                Icon::Chats,
                "No chats to export",
                "Chats you start show here.",
                None,
                l,
            ));
        }
        let shown: Vec<AnyElement> = chats
            .iter()
            .filter(|(_, title)| matches(title, &query))
            .map(|(id, title)| {
                let (id, title) = (*id, title.clone());
                row(account_id("export", &id), title.clone())
                    .lead(avatar(id, &title, 36., l, cx))
                    .on_click(move |_, window, cx| {
                        overlay::close_sheet(window, cx);
                        export(id, title.clone(), cx);
                    })
                    .into_any_element()
            })
            .collect();
        let list = if shown.is_empty() {
            empty_state(Icon::Chats, "No chat found", "Try another name.", None, l)
        } else {
            group(shown, INSET_AVATAR, l)
        };
        div()
            .flex()
            .flex_col()
            .gap_3()
            .child(footnote("The export is a file on this computer. Once it's saved, it's no longer protected by Songbird.", l))
            .child(div().px_4().flex().child(search_field(&self.query, "Search", l)))
            .child(list)
    }
}

/// A file name from a chat's title: what every system takes.
fn file_name(title: &str) -> String {
    let kept: String = title
        .chars()
        .map(|ch| {
            if ch.is_alphanumeric() || ch == ' ' || ch == '-' || ch == '_' {
                ch
            } else {
                '-'
            }
        })
        .collect();
    let kept = kept.trim().trim_matches('-').trim();
    if kept.is_empty() {
        "Songbird chat.txt".to_owned()
    } else {
        format!("Songbird chat with {kept}.txt")
    }
}

/// Where a save starts: the Downloads folder, else the home folder.
pub(super) fn downloads() -> PathBuf {
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from);
    match home {
        Some(home) => {
            let downloads = home.join("Downloads");
            if downloads.is_dir() { downloads } else { home }
        }
        // nosemgrep: rust.lang.security.temp-dir.temp-dir
        None => std::env::temp_dir(),
    }
}

/// Writes the export for its owner alone to read.
fn write_private(path: &Path, words: &str) -> std::io::Result<()> {
    use std::io::Write;
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    options.open(path)?.write_all(words.as_bytes())
}

/// Asks where the export goes, then asks the core for the chat as text and writes it there.
fn export(chat: [u8; 16], title: String, cx: &mut App) {
    let asked = cx.prompt_for_new_path(&downloads(), Some(&file_name(&title)));
    cx.spawn(async move |cx| {
        let Ok(Ok(Some(path))) = asked.await else {
            return;
        };
        cx.update(|cx| {
            let offset = chrono::Local::now().offset().local_minus_utc() / 60;
            send(
                cx,
                move |core| async move { core.export_chat(chat, offset).await },
                move |answer: Result<String, CoreError>, cx| match answer {
                    Ok(words) => match write_private(&path, &words) {
                        Ok(()) => {
                            let shown = path
                                .file_name()
                                .map(|n| n.to_string_lossy().into_owned())
                                .unwrap_or_default();
                            toast::show(format!("Saved {shown}"), cx);
                        }
                        Err(e) => {
                            log::warn!("couldn't write a chat's export: {e}");
                            toast::show("The export couldn't be written there.", cx);
                        }
                    },
                    Err(e) => toast::show(e.to_string(), cx),
                },
            );
        });
    })
    .detach();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_name_keeps_letters_and_drops_what_a_path_cannot_hold() {
        assert_eq!(
            file_name("Mara Ionescu"),
            "Songbird chat with Mara Ionescu.txt"
        );
        assert_eq!(file_name("a/b:c"), "Songbird chat with a-b-c.txt");
        assert_eq!(file_name("///"), "Songbird chat.txt");
    }

    #[test]
    fn six_reactions_whatever_was_kept() {
        let mut s = Settings {
            default_reactions: vec!["👍".to_owned()],
            ..Settings::default()
        };
        assert_eq!(slots(&s).len(), SLOTS);
        s.default_reactions = vec!["👍".to_owned(); 9];
        assert_eq!(slots(&s).len(), SLOTS);
    }
}
