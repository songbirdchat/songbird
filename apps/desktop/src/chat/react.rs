//! Reacting to a message from the pointer (D-0331): hovering a message shows a bar beside it,
//! the six quick reactions (Preferences → Chats), up to three emoji this device uses most, a
//! **+** that opens the whole emoji picker for a reaction, and the message's actions. One
//! reaction a person: another changes it, the same one again takes it back.
//!
//! This account's reaction shows on a soft accent-tinted circle wherever it is offered (the
//! bar, the menu's row, the **+** picker, the Reactions popover's "You" row), and is added
//! before **+** when it isn't among them (an emoticon as its picture). Pressing it takes it
//! back: "Your reaction, thumbs up. Click to remove."

use gpui_kit::{
    AnyElement, App, ClickEvent, Context, Div, Role, SharedString, Stateful, Window, div,
    prelude::*, px, relative,
};
use songbird_session::{ChatKind, MessageBody, MessageItem, ReactionItem};

use super::rows::name;
use super::view::Conversation;
use crate::design::{Icon, Look, c, hint, icon, popup, ring, text, wash};

/// The quick reactions shown, and the most used ones after them.
const QUICK: usize = 6;
const FREQUENT: usize = 3;
/// A button's side.
const BUTTON: f32 = 30.;
/// How strongly this account's reaction is tinted with the accent.
pub(super) const YOURS_TINT: f32 = 0.18;

/// A reaction a bar or the menu offers.
#[derive(Debug, Clone)]
pub(super) struct Choice {
    /// The emoji, or an emoticon's shortcode.
    pub emoji: String,
    /// An emoticon's picture.
    pub picture: Option<[u8; 32]>,
    /// It is this account's reaction now.
    pub yours: bool,
}

impl Choice {
    /// What a screen reader and the tooltip say.
    pub(super) fn label(&self) -> String {
        let item = ReactionItem {
            emoji: self.emoji.clone(),
            picture: self.picture,
            by: Vec::new(),
            mine: self.yours,
        };
        let called = super::reactions::reaction_name(&item);
        if self.yours {
            yours_label(&called)
        } else {
            format!("React with {called}")
        }
    }
}

/// "Your reaction, thumbs up. Click to remove."
pub(super) fn yours_label(called: &str) -> String {
    let lower = if called.starts_with(':') {
        called.to_owned()
    } else {
        called.to_lowercase()
    };
    format!("Your reaction, {lower}. Click to remove.")
}

/// The offered `quick` reactions, with this account's reaction `mine` marked, or added at the
/// end when it isn't among them.
pub(super) fn with_yours(quick: Vec<String>, mine: Option<&ReactionItem>) -> Vec<Choice> {
    let mut out: Vec<Choice> = quick
        .into_iter()
        .map(|emoji| Choice {
            yours: mine.is_some_and(|r| r.picture.is_none() && r.emoji == emoji),
            emoji,
            picture: None,
        })
        .collect();
    if let Some(r) = mine
        && !out.iter().any(|c| c.yours)
    {
        out.push(Choice {
            emoji: r.emoji.clone(),
            picture: r.picture,
            yours: true,
        });
    }
    out
}

/// A choice as a round button `side` points wide, its glyph `glyph` tall; the caller adds what
/// pressing it does.
pub(super) fn choice_button(
    id: SharedString,
    choice: &Choice,
    side: f32,
    glyph: f32,
    l: Look,
    cx: &mut App,
) -> Stateful<Div> {
    let label = choice.label();
    let drawn: AnyElement = choice
        .picture
        .and_then(|sha| crate::rich::reaction_picture(sha, glyph, cx))
        .unwrap_or_else(|| {
            let size = if choice.picture.is_some() {
                11.
            } else {
                glyph * 0.86
            };
            text(choice.emoji.clone(), size, glyph, l.p.foreground).into_any_element()
        });
    let yours = choice.yours;
    let tip = label.clone();
    div()
        .id(id)
        .role(Role::Button)
        .aria_label(SharedString::from(label))
        .aria_selected(yours)
        .focusable()
        .tab_stop(true)
        .focus_visible(move |s| s.shadow(ring(l)))
        .cursor_pointer()
        .size(px(side))
        .flex_none()
        .rounded_full()
        .flex()
        .items_center()
        .justify_center()
        .when(yours, |el| {
            el.bg(wash(l.p.primary, YOURS_TINT))
                .tooltip(move |_, cx| hint(tip.clone(), cx))
        })
        .hover(move |s| s.bg(c(l.p.accent)))
        .child(drawn)
}

impl Conversation {
    /// Whether this account can react to `m` here.
    pub(super) fn can_react(&self, m: &MessageItem, cx: &mut Context<Self>) -> bool {
        let follower = self
            .chat_item(cx)
            .is_some_and(|chat| chat.kind == ChatKind::Channel && !chat.blocked);
        !matches!(m.body, MessageBody::Deleted) && (self.can_send(cx) || follower)
    }

    /// The reactions the bar offers: the quick six, then up to three of this device's most used
    /// emoji not among them.
    pub(super) fn bar_reactions(&self, cx: &mut Context<Self>) -> Vec<String> {
        let mut out: Vec<String> = self
            .model
            .read(cx)
            .settings
            .default_reactions
            .iter()
            .take(QUICK)
            .cloned()
            .collect();
        let frequent: Vec<String> = crate::rich::frequent_emoji(cx)
            .into_iter()
            .filter(|e| !out.contains(e))
            .take(FREQUENT)
            .collect();
        out.extend(frequent);
        out
    }

    /// The reactions the bar and the menu offer for `m`, this account's marked or added.
    pub(super) fn bar_choices(&self, m: &MessageItem, cx: &mut Context<Self>) -> Vec<Choice> {
        let quick = self.bar_reactions(cx);
        with_yours(quick, m.reactions.iter().find(|r| r.mine))
    }

    /// A choice pressed: this account's reaction is taken back; another replaces it.
    pub(super) fn choose(&mut self, m: &MessageItem, choice: &Choice, cx: &mut Context<Self>) {
        if choice.yours {
            // The same text as the reaction takes it back, emoji or emoticon alike.
            crate::rich::react(self.chat, name(m), &choice.emoji, Some(&choice.emoji), cx);
        } else {
            self.react_to(m, &choice.emoji, cx);
        }
    }

    /// Reacts to `m` with `emoji` from the bar or the menu.
    pub(super) fn react_to(&mut self, m: &MessageItem, emoji: &str, cx: &mut Context<Self>) {
        // An emoticon reaction's text is its shortcode: an emoji replaces it, never matches it.
        let mine = m
            .reactions
            .iter()
            .find(|r| r.mine && r.picture.is_none())
            .map(|r| r.emoji.clone());
        crate::rich::react(self.chat, name(m), emoji, mine.as_deref(), cx);
    }

    /// The whole picker, reacting to `m`.
    pub(super) fn react_more(
        &mut self,
        m: &MessageItem,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mine = m.reactions.iter().find(|r| r.mine).cloned();
        crate::rich::reaction_picker(self.chat, name(m), mine, window, cx);
    }

    /// The bar beside a hovered message: reactions when this account can react, then the
    /// message's actions.
    pub(super) fn hover_bar(
        &mut self,
        m: &MessageItem,
        mine_side: bool,
        l: Look,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let hex = crate::shell::nav::hex(&m.id);
        let target = name(m);
        let reacts = self.can_react(m, cx);
        let choices = if reacts {
            self.bar_choices(m, cx)
        } else {
            Vec::new()
        };
        let button = |id: SharedString, label: SharedString| {
            div()
                .id(id)
                .role(Role::Button)
                .aria_label(label)
                .focusable()
                .tab_stop(true)
                .focus_visible(move |s| s.shadow(ring(l)))
                .cursor_pointer()
                .size(px(BUTTON))
                .flex_none()
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .hover(move |s| s.bg(c(l.p.accent)))
        };
        let emoji: Vec<AnyElement> = choices
            .into_iter()
            .enumerate()
            .map(|(i, choice)| {
                let message = m.clone();
                choice_button(format!("bar-{hex}-{i}").into(), &choice, BUTTON, 22., l, cx)
                    .on_click(cx.listener(move |this, _, _, cx| {
                        cx.stop_propagation();
                        this.choose(&message, &choice, cx);
                    }))
                    .into_any_element()
            })
            .collect();
        let more = reacts.then(|| {
            let message = m.clone();
            button(format!("bar-{hex}-more").into(), "More reactions".into())
                .on_click(cx.listener(move |this, _, window, cx| {
                    cx.stop_propagation();
                    this.react_more(&message, window, cx);
                }))
                .child(icon(Icon::Plus, 16., l.p.foreground))
        });
        let actions = button(format!("actions-{hex}").into(), "Message actions".into())
            .on_click(cx.listener(move |this, event: &ClickEvent, window, cx| {
                cx.stop_propagation();
                this.open_menu(target, event.position(), window, cx);
            }))
            .child(icon(Icon::ChevronDown, 14., l.p.foreground));
        let bar = popup(l, 20.)
            .id(SharedString::from(format!("bar-{hex}")))
            .role(Role::Toolbar)
            .aria_label("Reactions and actions")
            .absolute()
            .top(px(0.))
            .p(px(3.))
            .flex()
            .items_center()
            .gap(px(1.))
            .children(emoji)
            .children(more)
            .when(reacts, |el| {
                el.child(div().w(px(1.)).h(px(18.)).mx(px(2.)).bg(c(l.p.border)))
            })
            .child(actions);
        if mine_side {
            bar.right(relative(1.)).mr(px(6.)).into_any_element()
        } else {
            bar.left(relative(1.)).ml(px(6.)).into_any_element()
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn mine(emoji: &str, picture: Option<[u8; 32]>) -> ReactionItem {
        ReactionItem {
            emoji: emoji.to_owned(),
            picture,
            by: vec![[9; 16]],
            mine: true,
        }
    }

    #[test]
    fn your_reaction_is_marked_or_added_before_plus() {
        let quick = vec!["👍".to_owned(), "❤️".to_owned()];
        let marked = with_yours(quick.clone(), Some(&mine("❤️", None)));
        assert_eq!(marked.len(), 2);
        assert!(marked[1].yours && !marked[0].yours);
        let added = with_yours(quick.clone(), Some(&mine("🦉", None)));
        assert_eq!(added.len(), 3);
        assert!(added[2].yours);
        let emoticon = with_yours(quick, Some(&mine(":catjam:", Some([1; 32]))));
        assert_eq!(emoticon[2].picture, Some([1; 32]));
        assert_eq!(
            yours_label("Thumbs up"),
            "Your reaction, thumbs up. Click to remove."
        );
    }
}
