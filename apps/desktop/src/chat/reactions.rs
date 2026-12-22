//! Who reacted to a message: pressing a reaction chip opens the **Reactions** popover at the
//! chip, on that chip's tab (the best of WhatsApp Desktop and Signal Desktop, quieter than
//! both). A chip never toggles; reacting stays on the hover bar, its **+** and the menu.
//!
//! - **Tabs:** "All" and one per emoji or emoticon with its count (tabular figures), most
//!   first, the chosen one underlined in the accent; the row scrolls sideways when long.
//!   Left and right switch tabs; Esc closes.
//! - **Rows:** avatar, name and their reaction. This account's row is first, "You", with
//!   "Click to remove": pressing it (or Enter) takes the reaction back, the row fading out.
//!   Anyone else's row opens their profile. Others are newest first.
//! - **Live:** it follows the message while open, and closes when no reaction is left.
//! - Hovering a chip says who after 400 ms ("You and Ana", "Ana, Bo and 2 others").

use std::sync::Arc;
use std::time::Duration;

use gpui_kit::{
    Animation, AnimationExt as _, AnyElement, App, AppContext as _, Context, FocusHandle,
    FontFeatures, KeyDownEvent, Pixels, Point, Role, SharedString, WeakEntity, Window, div, point,
    prelude::*, px,
};
use songbird_design_tokens as dt;
use songbird_session::{MessageItem, ReactionItem};

use super::rows::{Name, name};
use super::view::Conversation;
use crate::core::model::attempt;
use crate::design::{Look, avatar, c, look, overlay, ring, text, wash};

/// How long a pointer rests on a chip before it says who reacted.
pub(super) const WHO_DELAY: Duration = Duration::from_millis(400);
/// The popover's width, and the most its list grows before it scrolls.
const WIDTH: f32 = 300.;
const LIST_MAX_H: f32 = 320.;
/// A row's avatar, and a reaction's picture at a row's end and in a tab.
const AVATAR: f32 = 28.;
const ROW_PICTURE: f32 = 20.;
const TAB_PICTURE: f32 = 16.;
/// How many names a chip's hint spells out before "and N others".
const NAMED: usize = 2;

/// Which reactions a tab shows.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Kind {
    All,
    One {
        emoji: String,
        picture: Option<[u8; 32]>,
    },
}

/// A locally added or changed reaction. Opening history and receiving a receipt are quiet.
pub(super) fn added(previous: &[ReactionItem], next: &[ReactionItem]) -> Option<Kind> {
    let own = next.iter().find(|r| r.mine)?;
    if previous
        .iter()
        .any(|r| r.mine && r.emoji == own.emoji && r.picture == own.picture)
    {
        return None;
    }
    Some(Kind::of(own))
}

impl Kind {
    pub(super) fn of(r: &ReactionItem) -> Self {
        Self::One {
            emoji: r.emoji.clone(),
            picture: r.picture,
        }
    }

    fn holds(&self, r: &ReactionItem) -> bool {
        match self {
            Self::All => true,
            Self::One { emoji, picture } => r.emoji == *emoji && r.picture == *picture,
        }
    }
}

/// Who reacted, as a chip's hint says it: `names` with "You" first, then newest first.
pub(super) fn who_reacted(names: &[String]) -> String {
    match names {
        [] => String::new(),
        [one] => one.clone(),
        [a, b] => format!("{a} and {b}"),
        [a, b, c] => format!("{a}, {b} and {c}"),
        _ => {
            let shown = names[..NAMED].join(", ");
            format!("{shown} and {} others", names.len() - NAMED)
        }
    }
}

/// What a screen reader says for a chip: "Thumbs up, 3 reactions, including yours".
pub(super) fn chip_label(name: &str, count: usize, mine: bool) -> String {
    let counted = if count == 1 {
        "1 reaction".to_owned()
    } else {
        format!("{count} reactions")
    };
    match (mine, count) {
        (false, _) => format!("{name}, {counted}"),
        (true, 1) => format!("{name}, {counted}, yours"),
        (true, _) => format!("{name}, {counted}, including yours"),
    }
}

/// A reaction's name: the emoji's, or an emoticon's shortcode.
pub(super) fn reaction_name(r: &ReactionItem) -> String {
    if r.picture.is_some() {
        return r.emoji.clone();
    }
    crate::rich::emoji_name(&r.emoji).unwrap_or_else(|| r.emoji.clone())
}

/// The reactors of `reactions` under `kind`: this account first, then the others newest
/// first. All takes the core's order across every emoji (`reacted`, newest first); one emoji's
/// tab takes its `by` reversed (the core lists them oldest first).
fn reactors<'a>(
    reactions: &'a [ReactionItem],
    reacted: &[[u8; 16]],
    kind: &Kind,
    me: Option<[u8; 16]>,
) -> Vec<([u8; 16], &'a ReactionItem)> {
    let shown: Vec<&ReactionItem> = reactions.iter().filter(|r| kind.holds(r)).collect();
    let of = |who: [u8; 16]| shown.iter().find(|r| r.by.contains(&who)).copied();
    let others: Vec<[u8; 16]> = match kind {
        Kind::All => reacted.to_vec(),
        Kind::One { .. } => shown
            .iter()
            .flat_map(|r| r.by.iter().rev().copied())
            .collect(),
    };
    me.into_iter()
        .chain(others.into_iter().filter(|who| Some(*who) != me))
        .filter_map(|who| of(who).map(|r| (who, r)))
        .collect()
}

/// The tabs: All, then each reaction, most first.
fn tabs(reactions: &[ReactionItem]) -> Vec<(Kind, usize)> {
    let mut each: Vec<&ReactionItem> = reactions.iter().collect();
    each.sort_by_key(|r| std::cmp::Reverse(r.by.len()));
    let all = reactions.iter().map(|r| r.by.len()).sum();
    std::iter::once((Kind::All, all))
        .chain(each.into_iter().map(|r| (Kind::of(r), r.by.len())))
        .collect()
}

/// Counts in tabular figures, so they don't shift as they change.
fn tabular() -> FontFeatures {
    FontFeatures(Arc::new(vec![("tnum".to_owned(), 1)]))
}

/// A reaction drawn `side` points tall: the emoji, or an emoticon's picture (its shortcode
/// until it comes).
fn glyph(r: &ReactionItem, side: f32, l: Look, cx: &mut App) -> AnyElement {
    r.picture
        .and_then(|sha| crate::rich::reaction_picture(sha, side, cx))
        .unwrap_or_else(|| {
            let size = if r.picture.is_some() {
                dt::font::SMALL
            } else {
                side * 0.85
            };
            text(r.emoji.clone(), size, side, l.p.foreground).into_any_element()
        })
}

impl Conversation {
    /// Where the chip `key` sits, for the popover; `fallback` (the press) when it hasn't been
    /// drawn.
    pub(super) fn chip_corner(&self, key: &str, fallback: Point<Pixels>) -> Point<Pixels> {
        self.chip_at.borrow().get(key).copied().unwrap_or(fallback) + point(px(0.), px(4.))
    }

    /// Opens the Reactions popover of message `target` at `at`, on tab `kind`.
    pub(super) fn open_reactions(
        &mut self,
        target: Name,
        kind: Kind,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(m) = self.items.iter().find(|m| name(m) == target).cloned() else {
            return;
        };
        for who in m.reactions.iter().flat_map(|r| r.by.iter()) {
            self.learn_name(*who, cx);
        }
        let conversation = cx.entity();
        let reduced = !self.model.read(cx).settings.animations;
        let view = cx.new(|cx| {
            // Live: the popover follows the message, and closes when no reaction is left.
            cx.observe_in(
                &conversation,
                window,
                |this: &mut Reactions, conversation, window, cx| {
                    let left = conversation
                        .read(cx)
                        .items
                        .iter()
                        .find(|m| name(m) == this.target)
                        .is_some_and(|m| !m.reactions.is_empty());
                    if left {
                        cx.notify();
                    } else {
                        overlay::close_popover(window, cx);
                    }
                },
            )
            .detach();
            Reactions {
                conversation: conversation.downgrade(),
                chat: self.chat,
                target,
                kind,
                focus: cx.focus_handle(),
                removing: false,
                reduced,
            }
        });
        let focus = view.read(cx).focus.clone();
        overlay::popover(at, "Reactions", view.into(), window, cx);
        window.focus(&focus, cx);
    }
}

/// The popover.
struct Reactions {
    conversation: WeakEntity<Conversation>,
    chat: [u8; 16],
    target: Name,
    kind: Kind,
    focus: FocusHandle,
    /// This account's reaction is being taken back (its row fades out).
    removing: bool,
    reduced: bool,
}

impl Reactions {
    fn message(&self, cx: &App) -> Option<MessageItem> {
        let conversation = self.conversation.upgrade()?;
        conversation
            .read(cx)
            .items
            .iter()
            .find(|m| name(m) == self.target)
            .cloned()
    }

    fn step(&mut self, forward: bool, cx: &mut Context<Self>) {
        let Some(m) = self.message(cx) else {
            return;
        };
        let all = tabs(&m.reactions);
        let at = all.iter().position(|(k, _)| *k == self.kind).unwrap_or(0);
        let next = if forward {
            (at + 1).min(all.len().saturating_sub(1))
        } else {
            at.saturating_sub(1)
        };
        if let Some((kind, _)) = all.get(next) {
            self.kind = kind.clone();
            cx.notify();
        }
    }

    /// A row pressed: this account's takes its reaction back; anyone else's opens their
    /// profile.
    fn press(&mut self, who: [u8; 16], yours: bool, window: &mut Window, cx: &mut Context<Self>) {
        if yours {
            self.remove(cx);
        } else {
            overlay::close_popover(window, cx);
            crate::info::open(who, window, cx);
        }
    }

    fn remove(&mut self, cx: &mut Context<Self>) {
        if self.removing {
            return;
        }
        self.removing = true;
        cx.notify();
        let chat = self.chat;
        let (author, id) = self.target;
        attempt(cx, "Couldn't remove the reaction", move |core| async move {
            core.react(chat, author, id, String::new()).await
        });
    }

    fn key(&mut self, event: &KeyDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        let forward = match event.keystroke.key.as_str() {
            "right" => true,
            "left" => false,
            _ => return,
        };
        self.step(forward, cx);
        cx.stop_propagation();
    }
}

impl Render for Reactions {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let Some(m) = self.message(cx) else {
            return div().into_any_element();
        };
        let all = tabs(&m.reactions);
        if !all.iter().any(|(k, _)| *k == self.kind) {
            self.kind = Kind::All;
        }
        let me = self
            .conversation
            .upgrade()
            .and_then(|c| c.read(cx).model.read(cx).me());
        if !m
            .reactions
            .iter()
            .any(|r| me.is_some_and(|me| r.by.contains(&me)))
        {
            self.removing = false;
        }
        let count = all.len();
        let tab_row = all
            .iter()
            .enumerate()
            .map(|(i, (kind, n))| {
                let on = *kind == self.kind;
                let (label, glyph_el): (String, AnyElement) = match kind {
                    Kind::All => (
                        format!("All, {n}"),
                        text("All", dt::font::SMALL, 18., l.p.foreground).into_any_element(),
                    ),
                    Kind::One { .. } => {
                        let r = m
                            .reactions
                            .iter()
                            .find(|r| kind.holds(r))
                            .expect("a tab is made from a reaction of the message");
                        (
                            format!("{}, {n}", reaction_name(r)),
                            glyph(r, TAB_PICTURE, l, cx),
                        )
                    }
                };
                let chosen = kind.clone();
                div()
                    .id(("reaction-tab", i))
                    .role(Role::Tab)
                    .aria_label(SharedString::from(label))
                    .aria_selected(on)
                    .aria_position_in_set(i + 1)
                    .aria_size_of_set(count)
                    .h(px(34.))
                    .px_2()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap_1()
                    .cursor_pointer()
                    .border_b_2()
                    .border_color(c(if on { l.p.primary } else { dt::Rgba(0) }))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        this.kind = chosen.clone();
                        cx.notify();
                    }))
                    .child(glyph_el)
                    .child(
                        text(
                            n.to_string(),
                            dt::font::SMALL,
                            18.,
                            if on {
                                l.p.foreground
                            } else {
                                l.p.muted_foreground
                            },
                        )
                        .font_features(tabular()),
                    )
                    .into_any_element()
            })
            .collect::<Vec<AnyElement>>();

        let people = reactors(&m.reactions, &m.reacted, &self.kind, me);
        let rows: Vec<AnyElement> = people
            .into_iter()
            .enumerate()
            .map(|(i, (who, r))| {
                let yours = Some(who) == me;
                let called = self
                    .conversation
                    .upgrade()
                    .map_or_else(String::new, |c| c.read(cx).author_name(who, cx));
                let label = if yours {
                    super::react::yours_label(&reaction_name(r))
                } else {
                    format!("{called} reacted {}. Open profile", reaction_name(r))
                };
                let row = div()
                    .id(("reactor", i))
                    .role(Role::Button)
                    .aria_label(SharedString::from(label))
                    .focusable()
                    .tab_stop(true)
                    .focus_visible(move |s| s.shadow(ring(l)))
                    .h(px(48.))
                    .px_3()
                    .flex()
                    .flex_none()
                    .items_center()
                    .gap_3()
                    .rounded(px(l.r.control))
                    .cursor_pointer()
                    .hover(move |s| s.bg(c(l.p.accent)))
                    .on_click(cx.listener(move |this, _, window, cx| {
                        this.press(who, yours, window, cx);
                    }))
                    .on_key_down(cx.listener(move |this, event: &KeyDownEvent, window, cx| {
                        if matches!(event.keystroke.key.as_str(), "enter" | "space") {
                            this.press(who, yours, window, cx);
                            cx.stop_propagation();
                        }
                    }))
                    .child(avatar(who, &called, AVATAR, l, cx))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .child(
                                text(called.clone(), dt::font::BODY_DESKTOP, 20., l.p.foreground)
                                    .truncate(),
                            )
                            .when(yours, |el| {
                                el.child(text(
                                    "Click to remove",
                                    dt::font::SMALL,
                                    16.,
                                    l.p.muted_foreground,
                                ))
                            }),
                    )
                    .child(
                        div()
                            .size(px(ROW_PICTURE + 10.))
                            .flex()
                            .flex_none()
                            .items_center()
                            .justify_center()
                            .rounded_full()
                            .when(yours, |el| {
                                el.bg(wash(l.p.primary, super::react::YOURS_TINT))
                            })
                            .child(glyph(r, ROW_PICTURE, l, cx)),
                    );
                if yours && self.removing && !self.reduced {
                    row.with_animation(
                        "reactor-leaving",
                        Animation::new(Duration::from_secs_f32(dt::motion::BASE / 1000.)),
                        |el, t| el.opacity(1. - t).h(px(48. * (1. - t))),
                    )
                    .into_any_element()
                } else if yours && self.removing {
                    row.opacity(0.).into_any_element()
                } else {
                    row.into_any_element()
                }
            })
            .collect();

        div()
            .id("reactions")
            .track_focus(&self.focus)
            .on_key_down(cx.listener(Self::key))
            .w(px(WIDTH))
            .max_w_full()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .id("reaction-tabs")
                    .role(Role::TabList)
                    .aria_label("Reactions")
                    .px_2()
                    .flex()
                    .gap_1()
                    .overflow_x_scroll()
                    .children(tab_row),
            )
            .child(
                div()
                    .id("reactors")
                    .role(Role::List)
                    .px_1()
                    .max_h(px(LIST_MAX_H))
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .children(rows),
            )
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reaction(emoji: &str, by: &[u8], mine: bool) -> ReactionItem {
        ReactionItem {
            emoji: emoji.to_owned(),
            picture: None,
            by: by.iter().map(|b| [*b; 16]).collect(),
            mine,
        }
    }

    #[test]
    fn only_a_new_own_reaction_pulses() {
        let own = [reaction("👍", &[1], true)];
        let both = [reaction("👍", &[1, 2], true)];
        let peer = [reaction("👍", &[2], false)];
        assert!(super::added(&[], &own).is_some());
        assert!(super::added(&own, &both).is_none());
        assert!(super::added(&peer, &both).is_some());
        assert!(super::added(&both, &peer).is_none());
        assert!(super::added(&own, &[]).is_none());
        let mut picture = own.clone();
        picture[0].picture = Some([3; 32]);
        assert!(super::added(&own, &picture).is_some());
    }

    #[test]
    fn a_chip_says_who_in_few_words() {
        let n = |v: &[&str]| v.iter().map(|s| (*s).to_owned()).collect::<Vec<_>>();
        assert_eq!(who_reacted(&n(&["You", "Ana"])), "You and Ana");
        assert_eq!(who_reacted(&n(&["Ana", "Bo", "Cy"])), "Ana, Bo and Cy");
        assert_eq!(
            who_reacted(&n(&["Ana", "Bo", "Cy", "Di"])),
            "Ana, Bo and 2 others"
        );
        assert_eq!(
            chip_label("Thumbs up", 3, true),
            "Thumbs up, 3 reactions, including yours"
        );
        assert_eq!(chip_label("Owl", 1, false), "Owl, 1 reaction");
    }

    #[test]
    fn you_come_first_then_the_newest() {
        let me = [9; 16];
        let reactions = vec![
            reaction("👍", &[1, 9, 2], true),
            reaction("🦉", &[3], false),
        ];
        // The core's order across every emoji, newest first: the owl came after 2's thumb.
        let reacted = [[3; 16], [2; 16], [9; 16], [1; 16]];
        let all = reactors(&reactions, &reacted, &Kind::All, Some(me));
        let order: Vec<u8> = all.iter().map(|(who, _)| who[0]).collect();
        assert_eq!(order, vec![9, 3, 2, 1]);
        let thumbs = reactors(&reactions, &reacted, &Kind::of(&reactions[0]), Some(me));
        let order: Vec<u8> = thumbs.iter().map(|(who, _)| who[0]).collect();
        assert_eq!(order, vec![9, 2, 1]);
        let owls = reactors(&reactions, &reacted, &Kind::of(&reactions[1]), Some(me));
        assert_eq!(owls.len(), 1);
        let t = tabs(&reactions);
        assert_eq!(t[0], (Kind::All, 4));
        assert_eq!(t[1].1, 3);
    }
}
