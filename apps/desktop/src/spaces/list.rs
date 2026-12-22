//! The Spaces destination: NSH's intro card "Bring your groups together" until
//! the person is in a space, else New space and one block per space (its mark, its first
//! groups, View all); then the channels followed, with Find channels.
//!
//! A space is a community: an announcement group the core can list groups for. To a screen
//! reader each block and the channels are list boxes; the open space or chat is selected.

use std::collections::HashMap;

use gpui_kit::{
    AnyElement, AnyView, App, ClickEvent, Context, Entity, FontWeight, Global, Role, SharedString,
    Subscription, Window, div, prelude::*, px,
};
use songbird_design_tokens as dt;
use songbird_session::{ChatItem, ChatKind, CoreError, CoreEvent, Received};

use crate::chats::{counted, key, shown_title};
use crate::core::model::{AppModel, model as app_model, run};
use crate::design::{
    Icon, Look, avatar, button, c, card, footnote, icon, icon_btn, look, ring, said, section_title,
    text,
};
use crate::shell::nav::{self, Nav};
use crate::shell::page::list_header;

/// Bumped when this app changed which groups a space holds, so the list reads them again.
#[derive(Default)]
struct Changed(u64);

impl Global for Changed {}

/// Tells the Spaces list that a space's groups changed here.
pub fn changed(cx: &mut App) {
    let next = cx.try_global::<Changed>().map_or(1, |c| c.0 + 1);
    cx.set_global(Changed(next));
}

/// Groups a space's block lists before "View all".
const BLOCK_GROUPS: usize = 3;

/// The page key of a space's home.
#[must_use]
pub fn home_key(space: &[u8; 16]) -> String {
    format!("space-{}", nav::hex(space))
}

/// A space's mark (NSH's community_mark): its colour in a rounded square with its initials,
/// and the small Spaces badge, ringed in the surface it sits on.
pub fn space_mark(id: [u8; 16], name: &str, size: f32, l: Look) -> AnyElement {
    let disc = (size * 0.4 / 2.).round().mul_add(2., 0.).max(16.);
    let radius = if size >= 64. { l.r.sheet } else { l.r.control };
    div()
        .relative()
        .size(px(size))
        .flex_none()
        .child(
            div()
                .size_full()
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(radius))
                .border_1()
                .border_color(c(l.p.border))
                .bg(c(crate::design::avatar::hue(&id, l)))
                .text_size(px((size * 0.4).max(11.)))
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(c(l.p.avatar_foreground))
                .child(crate::design::avatar::initials(name)),
        )
        .child(
            div()
                .absolute()
                .right(px(-4.))
                .bottom(px(-4.))
                .size(px(disc + 4.))
                .rounded_full()
                .bg(c(l.p.pane))
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .size(px(disc))
                        .rounded_full()
                        .bg(c(l.p.secondary))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(icon(
                            Icon::Spaces,
                            (disc * 0.6 / 2.).round() * 2.,
                            l.p.muted_foreground,
                        )),
                ),
        )
        .into_any_element()
}

/// An action's lead: a 40pt rounded square in the accent (rounded squares are spaces and
/// actions; circles are people, groups and channels).
pub fn square_tile(glyph: Icon, l: Look) -> AnyElement {
    div()
        .size(px(40.))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .rounded(px(l.r.control))
        .bg(c(l.p.accent))
        .child(icon(glyph, 20., l.p.primary))
        .into_any_element()
}

/// The count of unread messages on its capsule, drawn only (the row's label says it).
fn count(unread: u32, muted: bool, l: Look) -> AnyElement {
    let (plate, ink) = if muted {
        (l.p.muted_foreground, l.p.background)
    } else {
        (l.p.primary, l.p.primary_foreground)
    };
    div()
        .min_w(px(20.))
        .h(px(20.))
        .px(px(6.))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .rounded_full()
        .bg(c(plate))
        .text_size(px(dt::font::CAPTION))
        .font_weight(FontWeight::BOLD)
        .text_color(c(ink))
        .child(SharedString::from(unread.to_string()))
        .into_any_element()
}

/// Where a row sits in its list box.
#[derive(Clone, Copy)]
pub struct At {
    /// Its place, from 0.
    pub index: usize,
    /// The list's length.
    pub count: usize,
    /// It is the open thing.
    pub chosen: bool,
}

/// One row of the Spaces tab (NSH's list_row): a 40pt lane, a one-line title and a one-line
/// subtitle, so every row keeps one height; an option of its list box.
#[allow(clippy::too_many_arguments, reason = "a row's parts, each said once")]
pub fn list_row(
    id: impl Into<gpui_kit::ElementId>,
    lead: AnyElement,
    title: String,
    subtitle: Option<String>,
    trailing: Option<AnyElement>,
    spoken: String,
    at: At,
    l: Look,
    on_click: impl Fn(&ClickEvent, &mut Window, &mut App) + 'static,
) -> AnyElement {
    div()
        .id(id)
        .role(Role::ListBoxOption)
        .aria_label(SharedString::from(spoken))
        .aria_selected(at.chosen)
        .aria_position_in_set(at.index + 1)
        .aria_size_of_set(at.count)
        .focusable()
        .tab_stop(true)
        .cursor_pointer()
        .mx_2()
        .px_2()
        .min_h(px(60.))
        .py(px(10.))
        .flex()
        .flex_none()
        .items_center()
        .gap_3()
        .rounded(px(l.r.control))
        .when(at.chosen, |el| el.bg(c(l.p.sidebar_accent)))
        .hover(move |s| if at.chosen { s } else { s.bg(c(l.p.muted)) })
        .focus_visible(move |s| s.bg(c(l.p.accent)).shadow(ring(l)))
        .on_click(on_click)
        .child(lead)
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(text(title, dt::font::BODY_DESKTOP, 20., l.p.foreground).truncate())
                .children(
                    subtitle
                        .map(|s| text(s, dt::font::SMALL, 18., l.p.muted_foreground).truncate()),
                ),
        )
        .children(trailing)
        .into_any_element()
}

/// A group's or a channel's row: its last line and unread count; opens the chat.
pub fn chat_line(chat: &ChatItem, at: At, l: Look, cx: &mut App) -> AnyElement {
    let id = chat.id;
    let announcement = chat.kind == ChatKind::Announcement;
    let title = if announcement {
        "Announcements".to_owned()
    } else {
        shown_title(chat)
    };
    let line = if chat.preview.is_empty() {
        "No messages yet".to_owned()
    } else {
        chat.preview.clone()
    };
    let mut spoken = format!("{title}, {line}");
    if chat.unread > 0 {
        spoken.push_str(&format!(
            ", {}",
            counted(chat.unread as usize, "unread message", "unread messages")
        ));
    }
    let trailing = (chat.unread > 0).then(|| count(chat.unread, chat.muted, l));
    list_row(
        ("space-chat", key(&id)),
        if announcement {
            square_tile(Icon::Megaphone, l)
        } else {
            avatar(id, &title, 40., l, cx).into_any_element()
        },
        title,
        Some(line),
        trailing,
        spoken,
        at,
        l,
        move |_, _, cx| nav::open_chat(id, cx),
    )
}

/// A run of rows: a list box named `label`.
pub fn list_box(
    id: impl Into<gpui_kit::ElementId>,
    label: impl Into<SharedString>,
    rows: Vec<AnyElement>,
) -> AnyElement {
    div()
        .id(id)
        .role(Role::ListBox)
        .aria_label(label.into())
        .flex()
        .flex_col()
        .flex_none()
        .gap(px(2.))
        .children(rows)
        .into_any_element()
}

fn visible(chat: &ChatItem) -> bool {
    !chat.locked && !chat.blocked && !chat.request && !chat.state.archived
}

/// The Spaces destination's content.
struct List {
    model: Entity<AppModel>,
    nav: Entity<Nav>,
    /// Each space's groups, by the space's announcement group, as the core last listed them.
    spaces: HashMap<[u8; 16], Vec<[u8; 16]>>,
    /// The announcement groups `spaces` was read for.
    read_for: Vec<[u8; 16]>,
    revision: u64,
    _subscriptions: Vec<Subscription>,
}

pub fn build(_window: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|cx| {
        let model = app_model(cx);
        let nav = nav::state(cx);
        let subscriptions = vec![
            cx.observe(&model, |this: &mut List, _, cx| {
                this.reread(false, cx);
                cx.notify();
            }),
            cx.observe(&nav, |_, _, cx| cx.notify()),
            cx.subscribe(&model, |this: &mut List, _, event: &CoreEvent, cx| {
                if let CoreEvent::Received(
                    Received::GroupUpdated { .. }
                    | Received::Joined { .. }
                    | Received::RemovedFromGroup { .. },
                ) = event
                {
                    this.reread(true, cx);
                }
            }),
            cx.observe_global::<Changed>(|this: &mut List, cx| this.reread(true, cx)),
        ];
        let mut list = List {
            model,
            nav,
            spaces: HashMap::new(),
            read_for: Vec::new(),
            revision: 0,
            _subscriptions: subscriptions,
        };
        list.reread(true, cx);
        list
    })
    .into()
}

/// Asks the core for every announcement group's groups; the ones it can list are spaces.
pub async fn read_spaces(
    core: std::sync::Arc<songbird_session::Core>,
    announcements: Vec<[u8; 16]>,
) -> HashMap<[u8; 16], Vec<[u8; 16]>> {
    let mut found = HashMap::new();
    for a in announcements {
        let groups: Result<Option<Vec<[u8; 16]>>, CoreError> = core.community_groups(a).await;
        if let Ok(Some(groups)) = groups {
            found.insert(a, groups);
        }
    }
    found
}

impl List {
    /// Reads the spaces again when the announcement groups changed (or `always`).
    fn reread(&mut self, always: bool, cx: &mut Context<Self>) {
        let announcements: Vec<[u8; 16]> = self
            .model
            .read(cx)
            .chats
            .iter()
            .filter(|c| visible(c) && c.kind == ChatKind::Announcement)
            .map(|c| c.id)
            .collect();
        if !always && announcements == self.read_for {
            return;
        }
        self.read_for.clone_from(&announcements);
        self.revision = self.revision.wrapping_add(1);
        let revision = self.revision;
        run(
            cx,
            move |core| read_spaces(core, announcements),
            move |this: &mut List, found, cx| {
                if revision != this.revision {
                    return;
                }
                this.spaces = found;
                cx.notify();
            },
        );
    }

    /// One space: its row, its first groups, and View all.
    fn block(
        &self,
        space: &ChatItem,
        open: Option<&SharedString>,
        chat: Option<[u8; 16]>,
        l: Look,
        cx: &mut App,
    ) -> AnyElement {
        let id = space.id;
        let title = shown_title(space);
        let groups = self.spaces.get(&id).cloned().unwrap_or_default();
        let mut mine: Vec<ChatItem> = {
            let app = self.model.read(cx);
            groups
                .iter()
                .filter_map(|g| app.chat(*g).filter(|c| visible(c)).cloned())
                .collect()
        };
        mine.sort_by_key(|c| std::cmp::Reverse(c.last_ms));
        let shown: Vec<&ChatItem> = mine.iter().take(BLOCK_GROUPS).collect();
        let more = mine.len() > shown.len();
        let count = shown.len() + 2 + usize::from(more);
        let here = open.is_some_and(|k| k.as_ref() == home_key(&id));
        let summary = if mine.is_empty() {
            "No groups yet".to_owned()
        } else {
            counted(mine.len(), "group", "groups")
        };
        let mut rows = vec![list_row(
            ("space", key(&id)),
            space_mark(id, &title, 40., l),
            title.clone(),
            Some(summary.clone()),
            Some(icon(Icon::ChevronRight, 18., l.p.muted_foreground).into_any_element()),
            format!("{title}, space, {summary}"),
            At {
                index: 0,
                count,
                chosen: here,
            },
            l,
            move |_, window, cx| super::open(id, window, cx),
        )];
        rows.push(chat_line(
            space,
            At {
                index: 1,
                count,
                chosen: chat == Some(id) && open.is_none(),
            },
            l,
            cx,
        ));
        for (i, group) in shown.iter().enumerate() {
            rows.push(chat_line(
                group,
                At {
                    index: i + 2,
                    count,
                    chosen: chat == Some(group.id) && open.is_none(),
                },
                l,
                cx,
            ));
        }
        if more {
            rows.push(view_all(id, &title, count, l));
        }
        div()
            .pt_3()
            .child(list_box(("space-block", key(&id)), title, rows))
            .into_any_element()
    }
}

/// A block's last row: View all, to the space's home.
fn view_all(id: [u8; 16], title: &str, count: usize, l: Look) -> AnyElement {
    div()
        .id(("space-all", key(&id)))
        .role(Role::ListBoxOption)
        .aria_label(SharedString::from(format!("View all of {title}")))
        .aria_selected(false)
        .aria_position_in_set(count)
        .aria_size_of_set(count)
        .focusable()
        .tab_stop(true)
        .cursor_pointer()
        .mx_2()
        .pl(px(60.))
        .pr_2()
        .h(px(44.))
        .flex()
        .flex_none()
        .items_center()
        .rounded(px(l.r.control))
        .text_color(c(l.p.primary))
        .hover(move |s| s.bg(c(l.p.muted)))
        .focus_visible(move |s| s.bg(c(l.p.accent)).shadow(ring(l)))
        .on_click(move |_, window, cx| super::open(id, window, cx))
        .child(
            text("View all", dt::font::BODY_DESKTOP, 20., l.p.primary)
                .flex_1()
                .font_weight(FontWeight::MEDIUM),
        )
        .child(icon(Icon::ChevronRight, 18., l.p.primary))
        .into_any_element()
}

impl Render for List {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let (open, chat) = {
            let nav = self.nav.read(cx);
            let open = nav.root_key().filter(|k| k.starts_with("space-")).cloned();
            (open, nav.chat)
        };
        let (spaces, channels): (Vec<ChatItem>, Vec<ChatItem>) = {
            let app = self.model.read(cx);
            (
                app.chats
                    .iter()
                    .filter(|c| {
                        visible(c)
                            && c.kind == ChatKind::Announcement
                            && self.spaces.contains_key(&c.id)
                    })
                    .cloned()
                    .collect(),
                app.chats
                    .iter()
                    .filter(|c| visible(c) && c.kind == ChatKind::Channel)
                    .cloned()
                    .collect(),
            )
        };
        let actions = vec![
            icon_btn("new-space-head", Icon::Plus, "New space")
                .on_click(|_, window, cx| super::new_space(window, cx))
                .into_any_element(),
        ];
        let mut body = div().flex().flex_col().pb_4();
        if spaces.is_empty() {
            body = body.child(
                div().px_4().pt_3().child(
                    card(l)
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap_3()
                        .py_6()
                        .px_4()
                        .child(
                            div()
                                .size(px(56.))
                                .flex()
                                .items_center()
                                .justify_center()
                                .rounded(px(l.r.control))
                                .bg(c(l.p.accent))
                                .child(icon(Icon::Spaces, 28., l.p.primary)),
                        )
                        .child(
                            div()
                                .id("spaces-intro")
                                .role(Role::Heading)
                                .aria_level(2)
                                .aria_label("Bring your groups together")
                                .text_center()
                                .text_size(px(dt::font::TITLE))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(c(l.p.foreground))
                                .child("Bring your groups together"),
                        )
                        .child(
                            said(
                                "A space keeps related groups in one place, with an announcement group to reach everyone at once.",
                                dt::font::SMALL,
                                20.,
                                l.p.muted_foreground,
                            )
                            .text_center()
                            .max_w(px(320.)),
                        )
                        .child(
                            button("new-space-intro", "New space")
                                .outline()
                                .on_click(|_, window, cx| super::new_space(window, cx)),
                        ),
                ),
            );
        } else {
            body = body.child(div().pt_2().child(list_box(
                "spaces-new",
                "New space",
                vec![list_row(
                    "space-new",
                    square_tile(Icon::Plus, l),
                    "New space".into(),
                    None,
                    None,
                    "New space".into(),
                    At {
                        index: 0,
                        count: 1,
                        chosen: open.as_ref().is_some_and(|k| k.as_ref() == "new-space"),
                    },
                    l,
                    |_, window, cx| super::new_space(window, cx),
                )],
            )));
            for space in &spaces {
                let block = self.block(space, open.as_ref(), chat, l, cx);
                body = body.child(block);
            }
        }
        body = body.child(section_title("Channels", l));
        let count = channels.len() + 1;
        let mut rows: Vec<AnyElement> = channels
            .iter()
            .enumerate()
            .map(|(i, ch)| {
                chat_line(
                    ch,
                    At {
                        index: i,
                        count,
                        chosen: chat == Some(ch.id) && open.is_none(),
                    },
                    l,
                    cx,
                )
            })
            .collect();
        let finding = open.is_none()
            && self
                .nav
                .read(cx)
                .root_key()
                .is_some_and(|k| k.as_ref() == "find-channels");
        rows.push(list_row(
            "find-channels",
            square_tile(Icon::Search, l),
            "Find channels".into(),
            None,
            Some(icon(Icon::ChevronRight, 18., l.p.muted_foreground).into_any_element()),
            "Find channels".into(),
            At {
                index: count - 1,
                count,
                chosen: finding,
            },
            l,
            |_, window, cx| super::find_channels(window, cx),
        ));
        body = body
            .child(list_box("channels", "Channels", rows))
            .child(footnote(
                "Channels are one-way: admins post, followers read.",
                l,
            ));
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(list_header("Spaces", actions, l))
            .child(
                div()
                    .id("spaces-scroll")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(body),
            )
    }
}
