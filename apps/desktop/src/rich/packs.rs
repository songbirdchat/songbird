//! "Stickers and packs" (MSG-94): the installed packs of each kind, to move up or down and
//! remove; adding one from its link, with how far it has come and Cancel; the picker as it
//! will look; and how GIF search stays private.

use std::time::Duration;

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{
    App, AppContext as _, Context, Entity, ImageSource, ObjectFit, Role, SharedString, Window, div,
    img, prelude::*, px,
};
use songbird_design_tokens as dt;
use songbird_session::{PackInfo, PackKind};

use super::bubbles::{progress_ring, reduced};
use super::store::store;
use crate::core::model::{core, run};
use crate::design::parts::Spoken as _;
use crate::design::{
    INSET_TILE, Icon, Look, button, c, card, field, footnote, group, icon_btn, look, overlay, row,
    section_title, segmented, small, spinner, text, toast,
};
use crate::shell::{nav, page};

const KEY: &str = "stickers-and-packs";

const KINDS: [(PackKind, &str); 4] = [
    (PackKind::Stickers, "Stickers"),
    (PackKind::Scene, "Chat scenes"),
    (PackKind::Sounds, "Sound stickers"),
    (PackKind::Emoticons, "Emoticons"),
];

struct Packs {
    kind: PackKind,
    packs: Option<Vec<PackInfo>>,
    link: Entity<InputState>,
    adding: bool,
    /// Objects done and in all, while a pack is added.
    progress: (u32, u32),
    cancelled: bool,
    problem: Option<SharedString>,
    /// The pack went in: empty the link field at the next draw (it needs the window).
    clear_link: bool,
}

/// Opens "Stickers and packs".
pub fn open(window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| {
        let link = cx.new(|cx| InputState::new(window, cx).placeholder("Paste a pack link"));
        cx.subscribe_in(
            &link,
            window,
            |this: &mut Packs, _, event: &InputEvent, _, cx| match event {
                InputEvent::PressEnter { .. } => this.add(cx),
                InputEvent::Change => {
                    this.problem = None;
                    cx.notify();
                }
                _ => {}
            },
        )
        .detach();
        let mut this = Packs {
            kind: PackKind::Stickers,
            packs: None,
            link,
            adding: false,
            progress: (0, 0),
            cancelled: false,
            problem: None,
            clear_link: false,
        };
        this.load(cx);
        this
    });
    nav::push(KEY, view, cx);
}

impl Packs {
    fn load(&mut self, cx: &mut Context<Self>) {
        run(
            cx,
            |core| async move { core.packs().await },
            |this: &mut Self, packs, cx| {
                this.packs = Some(packs.unwrap_or_else(|e| {
                    log::warn!("packs: {e}");
                    Vec::new()
                }));
                cx.notify();
            },
        );
    }

    fn of_kind(&self) -> Vec<PackInfo> {
        self.packs
            .iter()
            .flatten()
            // A photo set as a chat's scene is a pack only underneath (D-0340).
            .filter(|p| p.kind == self.kind && !p.photo)
            .cloned()
            .collect()
    }

    fn add(&mut self, cx: &mut Context<Self>) {
        let link = self.link.read(cx).value().trim().to_owned();
        if link.is_empty() || self.adding {
            return;
        }
        self.adding = true;
        self.progress = (0, 0);
        self.cancelled = false;
        self.problem = None;
        cx.notify();
        // The core counts the pack's objects as they arrive and are checked.
        cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor()
                    .timer(Duration::from_millis(150))
                    .await;
                let going = this.update(cx, |this, cx| {
                    if let Some(progress) = core(cx).pack_install_progress() {
                        this.progress = progress;
                        cx.notify();
                    }
                    this.adding
                });
                if !matches!(going, Ok(true)) {
                    break;
                }
            }
        })
        .detach();
        run(
            cx,
            move |core| async move { core.install_pack(link).await },
            |this: &mut Self, added, cx| {
                this.adding = false;
                match added {
                    Ok(pack) => {
                        this.kind = pack.kind;
                        toast::show(format!("Added {}", pack.title), cx);
                        this.clear_link = true;
                        this.load(cx);
                    }
                    // Cancelled: nothing was kept, and nothing went wrong.
                    Err(_) if this.cancelled => {}
                    Err(e) => this.problem = Some(e.to_string().into()),
                }
                cx.notify();
            },
        );
    }

    fn cancel(&mut self, cx: &mut Context<Self>) {
        self.cancelled = true;
        core(cx).cancel_pack_install();
        cx.notify();
    }

    fn move_pack(&mut self, pack: [u8; 16], up: bool, cx: &mut Context<Self>) {
        run(
            cx,
            move |core| async move { core.move_pack(pack, up).await },
            |this: &mut Self, moved, cx| {
                if let Err(e) = moved {
                    log::warn!("move pack: {e}");
                    toast::show("Couldn't move the pack.", cx);
                }
                this.load(cx);
            },
        );
    }

    fn remove(&mut self, pack: PackInfo, window: &mut Window, cx: &mut Context<Self>) {
        let this = cx.entity().downgrade();
        overlay::confirm(
            &format!("Remove “{}”?", pack.title),
            "It leaves your picker. You can add it again from its link.",
            "Remove",
            window,
            cx,
            move |_, cx| {
                let _gone = this.update(cx, |_, cx| {
                    let (id, title) = (pack.id, pack.title.clone());
                    run(
                        cx,
                        move |core| async move { core.remove_pack(id).await },
                        move |this: &mut Self, removed, cx| {
                            match removed {
                                Ok(()) => toast::show(format!("Removed {title}"), cx),
                                Err(e) => {
                                    log::warn!("remove pack: {e}");
                                    toast::show("Couldn't remove the pack.", cx);
                                }
                            }
                            this.load(cx);
                        },
                    );
                });
            },
        );
    }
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
        .child(div().flex_none().pt(px(1.)).child(crate::design::icon(
            Icon::ShieldCheck,
            16.,
            l.p.primary,
        )))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(text(note, dt::font::SMALL, 18., l.p.foreground)),
        )
}

/// One pack item as the picker draws it: its artwork once fetched, else its emoji.
fn item(
    pack: &PackInfo,
    at: usize,
    side: f32,
    glyph: f32,
    l: Look,
    cx: &mut App,
) -> gpui_kit::AnyElement {
    let Some(it) = pack.items.get(at) else {
        return text("🧩", glyph, glyph + 6., l.p.foreground).into_any_element();
    };
    let art = if pack.kind == PackKind::Sounds {
        None
    } else {
        let (id, object) = (pack.id, it.object);
        store(cx).update(cx, |s, cx| s.art(id, object, cx))
    };
    match art {
        Some(art) => img(ImageSource::Image(art))
            .size(px(side - 8.))
            .object_fit(ObjectFit::Contain)
            .into_any_element(),
        None => text(it.emoji.clone(), glyph, glyph + 6., l.p.foreground).into_any_element(),
    }
}

impl Packs {
    /// The picker as the composer shows it: this kind's packs along the top, the first one's
    /// items under them. Drawn only: it shows, it doesn't send.
    fn preview(&self, l: Look, cx: &mut App) -> gpui_kit::AnyElement {
        let packs = self.of_kind();
        let Some(first) = packs.first() else {
            return small("Nothing to preview yet.", l).into_any_element();
        };
        let heads: Vec<_> = packs
            .iter()
            .enumerate()
            .map(|(i, p)| {
                div()
                    .size(px(32.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(l.r.small))
                    .when(i == 0, |el| el.bg(c(l.p.accent)))
                    .child(item(p, 0, 32., 18., l, cx))
                    .into_any_element()
            })
            .collect();
        let items: Vec<_> = (0..first.items.len())
            .map(|i| {
                div()
                    .size(px(52.))
                    .flex()
                    .items_center()
                    .justify_center()
                    .rounded(px(l.r.small))
                    .bg(c(l.p.secondary))
                    .child(item(first, i, 52., 28., l, cx))
                    .into_any_element()
            })
            .collect();
        card(l)
            .p_3()
            .flex()
            .flex_col()
            .gap_2()
            .child(div().flex().gap_2().children(heads))
            .child(div().h(px(1.)).bg(c(l.p.border)))
            .child(div().flex().flex_wrap().gap_1().children(items))
            .into_any_element()
    }

    fn installing(&self, l: Look, cx: &mut Context<Self>) -> gpui_kit::AnyElement {
        let (done, total) = self.progress;
        #[allow(clippy::cast_precision_loss, reason = "a percentage")]
        let fraction = if total == 0 {
            0.
        } else {
            done as f32 / total as f32
        };
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_sign_loss,
            reason = "0 to 100"
        )]
        let percent = (fraction * 100.).round() as u32;
        div()
            .flex()
            .items_center()
            .gap_3()
            .py_1()
            .child(
                div()
                    .id("pack-progress")
                    .role(Role::ProgressIndicator)
                    .aria_label(SharedString::from(format!("Adding pack, {percent}%")))
                    .flex()
                    .items_center()
                    .gap_3()
                    .flex_1()
                    .child(progress_ring(
                        super::store::Progress {
                            fraction,
                            paused: false,
                        },
                        28.,
                        l.p.primary,
                    ))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .child(text(
                                "Adding pack",
                                dt::font::BODY_DESKTOP,
                                20.,
                                l.p.foreground,
                            ))
                            .child(text(
                                format!("{percent}%"),
                                dt::font::SMALL,
                                18.,
                                l.p.muted_foreground,
                            )),
                    ),
            )
            .child(
                button("pack-cancel", "Cancel")
                    .ghost()
                    .small()
                    .on_click(cx.listener(|this, _, _, cx| this.cancel(cx))),
            )
            .into_any_element()
    }
}

impl Render for Packs {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        if self.clear_link {
            self.clear_link = false;
            self.link.update(cx, |s, cx| s.set_value("", window, cx));
        }
        let label = KINDS
            .iter()
            .find(|(k, _)| *k == self.kind)
            .map_or("Stickers", |(_, t)| *t);
        let entity = cx.entity().downgrade();
        let labels: Vec<SharedString> = KINDS.iter().map(|(_, t)| SharedString::from(*t)).collect();
        let chosen = KINDS
            .iter()
            .position(|(k, _)| *k == self.kind)
            .unwrap_or_default();
        let kinds = segmented(
            "pack-kinds",
            "Kind of pack",
            &labels,
            chosen,
            l,
            move |i, _, cx| {
                let kind = KINDS.get(i).map_or(PackKind::Stickers, |(k, _)| *k);
                let _gone = entity.update(cx, |this, cx| {
                    this.kind = kind;
                    cx.notify();
                });
            },
        );
        let packs = self.of_kind();
        let count = packs.len();
        let installed = match &self.packs {
            None => div()
                .px_4()
                .child(spinner(20., l, reduced(cx)))
                .into_any_element(),
            Some(_) if packs.is_empty() => {
                footnote("None installed. Add one from a link below.", l).into_any_element()
            }
            Some(_) => {
                let rows: Vec<_> = packs
                    .iter()
                    .enumerate()
                    .map(|(i, p)| {
                        let (id, title) = (p.id, p.title.clone());
                        let author = if p.author.is_empty() {
                            "Unknown author"
                        } else {
                            p.author.as_str()
                        };
                        let lead = div()
                            .size(px(40.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .rounded(px(l.r.small))
                            .bg(c(l.p.secondary))
                            .child(item(p, 0, 40., 22., l, cx));
                        let removing = p.clone();
                        let hex = nav::hex(&id);
                        let actions =
                            div()
                                .flex()
                                .gap(px(2.))
                                .child(
                                    icon_btn(
                                        SharedString::from(format!("pack-up-{hex}")),
                                        Icon::ChevronUp,
                                        format!("Move {title} up"),
                                    )
                                    .disabled(i == 0)
                                    .on_click(cx.listener(
                                        move |this, _, _, cx| this.move_pack(id, true, cx),
                                    )),
                                )
                                .child(
                                    icon_btn(
                                        SharedString::from(format!("pack-down-{hex}")),
                                        Icon::ChevronDown,
                                        format!("Move {title} down"),
                                    )
                                    .disabled(i + 1 == count)
                                    .on_click(cx.listener(
                                        move |this, _, _, cx| this.move_pack(id, false, cx),
                                    )),
                                )
                                .child(
                                    icon_btn(
                                        SharedString::from(format!("pack-remove-{hex}")),
                                        Icon::Trash,
                                        format!("Remove {title}"),
                                    )
                                    .on_click(cx.listener(
                                        move |this, _, window, cx| {
                                            this.remove(removing.clone(), window, cx);
                                        },
                                    )),
                                );
                        row(SharedString::from(format!("pack-{hex}")), p.title.clone())
                            .subtitle(format!("{author} · {} items", p.items.len()))
                            .lead(lead)
                            .trailing(actions)
                            .into_any_element()
                    })
                    .collect();
                group(rows, INSET_TILE, l).into_any_element()
            }
        };
        let empty = self.link.read(cx).value().trim().is_empty();
        let note = self
            .problem
            .clone()
            .unwrap_or_else(|| "Someone shared a pack with you? Paste its link.".into());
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
                        button("pack-add", if self.adding { "Adding…" } else { "Add" })
                            .primary()
                            .disabled(empty || self.adding)
                            .on_click(cx.listener(|this, _, _, cx| this.add(cx))),
                    ),
            )
            .when(self.adding, |el| el.child(self.installing(l, cx)))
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
        let preview = self.preview(l, cx);
        let body = div()
            .flex()
            .flex_col()
            .gap_2()
            .child(div().px_4().pt_3().child(kinds))            .child(section_title("Preview", l))
            .child(div().px_4().child(preview))
            .child(section_title(format!("Installed {}", label.to_lowercase()), l))
            .child(installed)
            .child(section_title("Add a pack", l))
            .child(add)
            .child(footnote(
                "Packs are encrypted. Their link carries the key, so only people with the link can open them, and Songbird's servers can't see what's inside.",
                l,
            ))
            .child(section_title("GIFs", l))
            .child(div().px_4().child(privacy_note(
                "GIF searches go through Songbird's privacy proxy, so GIF providers never see who you are. A GIF you send is encrypted like any photo.",
                l,
            )));
        page::page(KEY, "Stickers and packs", Vec::new(), body, window, cx)
    }
}
