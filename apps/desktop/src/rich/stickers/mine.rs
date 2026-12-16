//! My stickers (D-0328), from Settings → Chats and the tray's **+**:
//!
//! - **Add a pack**: a pasted link opens its sheet;
//! - **Packs you're making**: Create a pack, and each pack being made (a deleted one waits out
//!   its Undo);
//! - **Added packs**, in the tray's order: dragged, or moved up and down, here and on the
//!   account's other devices; Copy link, Remove, and for this account's own packs Delete from
//!   Songbird (stickers already sent keep their pictures);
//! - Recent stickers' Clear, and how GIF search stays private.

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{
    AnyElement, App, AppContext as _, Context, Entity, Role, SharedString, Window, div, prelude::*,
    px,
};
use songbird_design_tokens as dt;
use songbird_session::{PackInfo, PackKind};

use super::art::{Art, Voice, sticker};
use super::shelf::shelf;
use super::{act, copy_link, is_pack_link, said};
use crate::core::model::send;
use crate::design::parts::Spoken as _;
use crate::design::{
    INSET_TILE, Icon, Look, button, c, field, footnote, group, icon, icon_btn, look, overlay, row,
    section_title, text, toast,
};
use crate::shell::{nav, page};

const KEY: &str = "my-stickers";
/// A pack's tile in its row.
const TILE: f32 = 40.;

/// A pack being dragged to a new place.
#[derive(Clone)]
struct Dragged {
    pack: [u8; 16],
    title: SharedString,
}

/// What follows the pointer while a pack is dragged.
struct Ghost(SharedString);

impl Render for Ghost {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        div()
            .px_3()
            .py_1()
            .rounded(px(l.r.control))
            .bg(c(l.p.popover))
            .border_1()
            .border_color(c(l.p.border))
            .text_color(c(l.p.foreground))
            .text_size(px(dt::font::BODY_DESKTOP))
            .child(self.0.clone())
    }
}

struct Mine {
    link: Entity<InputState>,
    problem: Option<SharedString>,
    /// The link went to its sheet: empty the field at the next draw (it needs the window).
    clear_link: bool,
}

/// Opens My stickers.
pub fn open(window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| {
        let link = cx.new(|cx| InputState::new(window, cx).placeholder("Paste a pack link"));
        cx.subscribe_in(
            &link,
            window,
            |this: &mut Mine, _, event: &InputEvent, window, cx| match event {
                InputEvent::PressEnter { .. } => this.open_link(window, cx),
                InputEvent::Change => {
                    this.problem = None;
                    cx.notify();
                }
                _ => {}
            },
        )
        .detach();
        let s = shelf(cx);
        cx.observe(&s, |_, _, cx| cx.notify()).detach();
        Mine {
            link,
            problem: None,
            clear_link: false,
        }
    });
    nav::push(KEY, view, cx);
}

/// A note about privacy: the shield and the sentence on a tinted plate, the words wrapping
/// in the width there is (the picker and this page).
pub fn privacy_note(note: &'static str, l: Look) -> gpui_kit::Stateful<gpui_kit::Div> {
    div()
        .id(SharedString::from(note))
        .spoken(note)
        .flex()
        .items_start()
        .gap_2()
        .px_3()
        .py_2()
        .rounded(px(l.r.control))
        .bg(c(l.p.info_bg))
        .child(
            div()
                .flex_none()
                .pt(px(1.))
                .child(icon(Icon::ShieldCheck, 16., l.p.primary)),
        )
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(text(note, dt::font::SMALL, 18., l.p.foreground)),
        )
}

/// `order` with `pack` moved to where `before` is.
fn moved(order: &[[u8; 16]], pack: [u8; 16], before: [u8; 16]) -> Vec<[u8; 16]> {
    if pack == before {
        return order.to_vec();
    }
    let mut out: Vec<[u8; 16]> = order.iter().copied().filter(|p| *p != pack).collect();
    let from = order.iter().position(|p| *p == pack);
    let to = order.iter().position(|p| *p == before);
    let at = out.iter().position(|p| *p == before).unwrap_or(out.len());
    // Dragged down, it goes after the one it was dropped on.
    let at = match (from, to) {
        (Some(f), Some(t)) if f < t => at + 1,
        _ => at,
    };
    out.insert(at.min(out.len()), pack);
    out
}

impl Mine {
    fn open_link(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let link = self.link.read(cx).value().trim().to_owned();
        if link.is_empty() {
            return;
        }
        if !is_pack_link(&link) {
            self.problem = Some("That isn't a sticker pack link.".into());
            cx.notify();
            return;
        }
        self.clear_link = true;
        super::open_link(&link, window, cx);
        cx.notify();
    }

    fn order(cx: &mut App) -> Vec<[u8; 16]> {
        shelf_packs(cx).iter().map(|p| p.id).collect()
    }

    fn reorder(order: Vec<[u8; 16]>, cx: &mut App) {
        act(cx, move |core| async move { core.order_packs(order).await });
    }

    fn step(pack: [u8; 16], earlier: bool, cx: &mut App) {
        let mut order = Self::order(cx);
        let Some(at) = order.iter().position(|p| *p == pack) else {
            return;
        };
        let other = if earlier {
            at.checked_sub(1)
        } else {
            Some(at + 1)
        };
        if let Some(other) = other.filter(|o| *o < order.len()) {
            order.swap(at, other);
            Self::reorder(order, cx);
        }
    }

    fn remove(pack: &PackInfo, window: &mut Window, cx: &mut App) {
        let (id, title) = (pack.id, pack.title.clone());
        overlay::confirm(
            &format!("Remove “{title}”?"),
            "It leaves your stickers on all your devices. Stickers already sent stay in their chats. You can add it again from its link.",
            "Remove",
            window,
            cx,
            move |_, cx| act(cx, move |core| async move { core.remove_pack(id).await }),
        );
    }

    fn delete_from_server(pack: &PackInfo, window: &mut Window, cx: &mut App) {
        let (id, title) = (pack.id, pack.title.clone());
        overlay::confirm(
            &format!("Delete “{title}” from Songbird?"),
            "Nobody can add it from its link any more. Stickers already sent keep their pictures, and it stays in your stickers until you remove it.",
            "Delete",
            window,
            cx,
            move |_, cx| {
                send(
                    cx,
                    move |core| async move { core.delete_pack_from_server(id).await },
                    |done, cx| match done {
                        Ok(()) => toast::show("Deleted from Songbird", cx),
                        Err(e) => toast::show(said(&e), cx),
                    },
                );
            },
        );
    }
}

/// The added packs, in the tray's order.
fn shelf_packs(cx: &mut App) -> Vec<PackInfo> {
    shelf(cx).read(cx).now().packs.clone()
}

/// A pack's cover as its row shows it.
fn cover(pack: &PackInfo, l: Look, cx: &mut App) -> AnyElement {
    let item = pack
        .items
        .iter()
        .find(|i| i.object == pack.cover)
        .or_else(|| pack.items.first());
    let art = item
        .filter(|i| i.content_type.starts_with("image/"))
        .and_then(|i| {
            let (id, object) = (pack.id, i.object);
            shelf(cx).update(cx, |s, cx| s.pack_art(id, object, cx))
        });
    let inside = match item {
        Some(i) => div()
            .size(px(TILE - 6.))
            .child(sticker(
                art.into(),
                &i.emoji,
                TILE - 6.,
                Voice::Silent,
                l.p.foreground,
                cx,
            ))
            .into_any_element(),
        None => icon(Icon::Sticker, 18., l.p.muted_foreground).into_any_element(),
    };
    div()
        .size(px(TILE))
        .flex_none()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(l.r.small))
        .bg(c(l.p.secondary))
        .child(inside)
        .into_any_element()
}

/// What kind of pack, in words, when it isn't stickers.
fn kind_words(kind: PackKind) -> Option<&'static str> {
    match kind {
        PackKind::Stickers => None,
        // Sound stickers live under Stickers (D-0329).
        PackKind::Sounds => None,
        PackKind::Scene => Some("Chat scene"),
        PackKind::Emoticons => Some("Emoticons"),
    }
}

impl Mine {
    fn added(&self, l: Look, cx: &mut Context<Self>) -> AnyElement {
        let packs = shelf_packs(cx);
        if packs.is_empty() {
            return footnote(
                "None yet. Open a sticker pack's link, or a pack card in a chat, and choose Add.",
                l,
            )
            .into_any_element();
        }
        let count = packs.len();
        let order: Vec<[u8; 16]> = packs.iter().map(|p| p.id).collect();
        let rows: Vec<AnyElement> = packs
            .iter()
            .enumerate()
            .map(|(i, p)| {
                let id = p.id;
                let hex = nav::hex(&id);
                let title = p.title.clone();
                let mut about = Vec::new();
                if let Some(kind) = kind_words(p.kind) {
                    about.push(kind.to_owned());
                }
                if p.own {
                    about.push("Yours".to_owned());
                } else if !p.author.trim().is_empty() {
                    about.push(p.author.clone());
                }
                about.push(if p.items.len() == 1 {
                    "1 item".to_owned()
                } else {
                    format!("{} items", p.items.len())
                });
                let removing = p.clone();
                let deleting = p.clone();
                let mut actions = div()
                    .flex()
                    .gap(px(2.))
                    .child(
                        icon_btn(
                            SharedString::from(format!("pack-up-{hex}")),
                            Icon::ChevronUp,
                            format!("Move {title} up"),
                        )
                        .disabled(i == 0)
                        .on_click(move |_, _, cx| Self::step(id, true, cx)),
                    )
                    .child(
                        icon_btn(
                            SharedString::from(format!("pack-down-{hex}")),
                            Icon::ChevronDown,
                            format!("Move {title} down"),
                        )
                        .disabled(i + 1 == count)
                        .on_click(move |_, _, cx| Self::step(id, false, cx)),
                    )
                    .child(
                        icon_btn(
                            SharedString::from(format!("pack-link-{hex}")),
                            Icon::Link,
                            format!("Copy the link of {title}"),
                        )
                        .on_click(move |_, _, cx| {
                            send(
                                cx,
                                move |core| async move { core.pack_link(id).await },
                                |link, cx| match link {
                                    Ok(link) => copy_link(&link, cx),
                                    Err(e) => toast::show(said(&e), cx),
                                },
                            );
                        }),
                    );
                if p.own {
                    actions = actions.child(
                        icon_btn(
                            SharedString::from(format!("pack-delete-{hex}")),
                            Icon::Cloud,
                            format!("Delete {title} from Songbird"),
                        )
                        .on_click(move |_, window, cx| {
                            Self::delete_from_server(&deleting, window, cx);
                        }),
                    );
                }
                actions = actions.child(
                    icon_btn(
                        SharedString::from(format!("pack-remove-{hex}")),
                        Icon::Trash,
                        format!("Remove {title}"),
                    )
                    .on_click(move |_, window, cx| Self::remove(&removing, window, cx)),
                );
                let dragged = Dragged {
                    pack: id,
                    title: title.clone().into(),
                };
                let order = order.clone();
                div()
                    .id(SharedString::from(format!("pack-drag-{hex}")))
                    .cursor_grab()
                    .on_drag(dragged, |d: &Dragged, _, _, cx| {
                        let title = d.title.clone();
                        cx.new(|_| Ghost(title))
                    })
                    .drag_over::<Dragged>(move |s, _, _, _| s.bg(c(l.p.accent)))
                    .on_drop(move |d: &Dragged, _, cx| {
                        if d.pack != id {
                            Self::reorder(moved(&order, d.pack, id), cx);
                        }
                    })
                    .child(
                        row(SharedString::from(format!("pack-{hex}")), title.clone())
                            .subtitle(about.join(" · "))
                            .lead(cover(p, l, cx))
                            .trailing(actions)
                            .on_click(move |_, window, cx| {
                                super::sheet::open(super::sheet::Source::Installed(id), window, cx);
                            }),
                    )
                    .into_any_element()
            })
            .collect();
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(group(rows, INSET_TILE, l))
            .child(footnote(
                "Drag a pack, or use the arrows, to change its place in the tray. The order and the packs follow you to your other devices.",
                l,
            ))
            .into_any_element()
    }

    fn making(&self, l: Look, cx: &mut Context<Self>) -> AnyElement {
        let s = shelf(cx);
        let (drafts, pending) = {
            let s = s.read(cx);
            (s.now().drafts.clone(), s.pending().cloned())
        };
        let mut rows = vec![
            row("pack-create", "Create a pack")
                .subtitle("Stickers, a chat scene or emoticons, from pictures on this computer.")
                .tile(Icon::Plus)
                .on_click(|e, window, cx| super::draft::create_menu(e.position(), window, cx))
                .into_any_element(),
        ];
        for d in drafts
            .iter()
            .filter(|d| pending.as_ref().is_none_or(|p| p.draft != d.id))
        {
            let id = d.id;
            let shown = d.cover.or_else(|| d.stickers.first().map(|s| s.id));
            let art = shown.and_then(|sticker| s.update(cx, |s, cx| s.draft_art(id, sticker, cx)));
            let lead = div()
                .size(px(TILE))
                .flex_none()
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(l.r.small))
                .bg(c(l.p.secondary))
                .child(match art {
                    Some(art) => div()
                        .size(px(TILE - 6.))
                        .child(sticker(
                            Art::Ready(art),
                            "",
                            TILE - 6.,
                            Voice::Silent,
                            l.p.foreground,
                            cx,
                        ))
                        .into_any_element(),
                    None => icon(Icon::Sticker, 18., l.p.muted_foreground).into_any_element(),
                });
            let count = match d.stickers.len() {
                1 => "1 sticker".to_owned(),
                n => format!("{n} stickers"),
            };
            let state = match (&d.published, d.unpublished_changes) {
                (None, _) => "Not shared yet",
                (Some(_), true) => "Changes not shared",
                (Some(_), false) => "Shared",
            };
            rows.push(
                row(
                    SharedString::from(format!("draft-{}", nav::hex(&id))),
                    super::draft::title_of(&d.title),
                )
                .subtitle(format!("{count} · {state}"))
                .lead(lead)
                .chevron()
                .on_click(move |_, window, cx| super::draft::open(id, window, cx))
                .into_any_element(),
            );
        }
        let undo = pending.map(|p| {
            div()
                .id("draft-undo")
                .role(Role::Status)
                .aria_label(SharedString::from(format!(
                    "Deleted {}",
                    super::draft::title_of(&p.title)
                )))
                .mx_4()
                .px_3()
                .py_2()
                .flex()
                .items_center()
                .gap_2()
                .rounded(px(l.r.control))
                .bg(c(l.p.secondary))
                .child(
                    text(
                        format!("Deleted “{}”.", super::draft::title_of(&p.title)),
                        dt::font::SMALL,
                        18.,
                        l.p.foreground,
                    )
                    .flex_1(),
                )
                .child(
                    button("draft-undo-button", "Undo")
                        .ghost()
                        .small()
                        .on_click(|_, _, cx| {
                            let s = shelf(cx);
                            s.update(cx, |s, cx| s.undo_delete(cx));
                        }),
                )
        });
        div()
            .flex()
            .flex_col()
            .gap_2()
            .children(undo)
            .child(group(rows, INSET_TILE, l))
            .into_any_element()
    }
}

impl Render for Mine {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        if self.clear_link {
            self.clear_link = false;
            self.link.update(cx, |s, cx| s.set_value("", window, cx));
        }
        let empty = self.link.read(cx).value().trim().is_empty();
        let note = self
            .problem
            .clone()
            .unwrap_or_else(|| "Someone shared a pack with you? Paste its link to see it.".into());
        let add = div()
            .px_4()
            .flex()
            .flex_col()
            .gap_2()
            .child(
                div()
                    .flex()
                    .items_start()
                    .gap_2()
                    .child(field(&self.link, "Pack link", l).flex_1())
                    .child(
                        button("pack-open", "Open")
                            .primary()
                            .disabled(empty)
                            .on_click(
                                cx.listener(|this, _, window, cx| this.open_link(window, cx)),
                            ),
                    ),
            )
            .child(div().id("pack-note").spoken(note.clone()).child(text(
                note,
                dt::font::SMALL,
                18.,
                if self.problem.is_some() {
                    l.p.destructive
                } else {
                    l.p.muted_foreground
                },
            )));
        let no_recent = shelf(cx).read(cx).now().recent.is_empty();
        let recent = group(
            [row("recent-clear", "Clear recent stickers")
                .tile(Icon::Clock)
                .disabled(no_recent)
                .on_click(|_, window, cx| {
                    overlay::confirm(
                        "Clear recent stickers?",
                        "The tray's Recent tab is emptied on this computer.",
                        "Clear",
                        window,
                        cx,
                        |_, cx| act(cx, |core| async move { core.clear_recent_stickers().await }),
                    );
                })
                .into_any_element()],
            INSET_TILE,
            l,
        );
        let body = div()
            .flex()
            .flex_col()
            .gap_2()
            .child(section_title("Add a pack", l))
            .child(add)
            .child(section_title("Packs you're making", l))
            .child(self.making(l, cx))
            .child(section_title("Added packs", l))
            .child(self.added(l, cx))
            .child(section_title("Recent", l))
            .child(recent)
            .child(footnote(
                "Packs are encrypted. Their link carries the key, so only people with the link, or with one of their stickers sent before, can open them. Songbird's servers can't see what's inside.",
                l,
            ))
            .child(section_title("GIFs", l))
            .child(div().px_4().child(privacy_note(
                "GIF searches go through Songbird's privacy proxy, so GIF providers never see who you are. A GIF you send is encrypted like any photo.",
                l,
            )));
        page::page(KEY, "My stickers", Vec::new(), body, window, cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_dropped_pack_takes_the_place_it_was_dropped_on() {
        let (a, b, c, d) = ([1; 16], [2; 16], [3; 16], [4; 16]);
        let order = [a, b, c, d];
        assert_eq!(moved(&order, d, b), vec![a, d, b, c]);
        assert_eq!(moved(&order, a, c), vec![b, c, a, d]);
        assert_eq!(moved(&order, b, b), vec![a, b, c, d]);
    }
}
