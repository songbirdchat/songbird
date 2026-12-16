//! Invites (PL-7) and Invite a friend (PL-8): this account's invite codes and whether each
//! was used (never by whom: the server keeps no list of who invited whom, D-0038), how many
//! more people it can invite, and the personal link with its QR code where this device may
//! share it. Only the main phone holds the key that link is made with, so a computer says so
//! and offers the codes instead.

use gpui_kit::component::ActiveTheme as _;
use gpui_kit::{
    AnyElement, App, Context, Entity, FontWeight, SharedString, Subscription, Window, div,
    prelude::*, px,
};
use songbird_design_tokens as dt;
use songbird_session::{CoreError, InviteCode};

use super::parts::{card_heading, copy, failed, loading, reduced, share, words};
use crate::core::model::{AppModel, model, run};
use crate::design::parts::Spoken as _;
use crate::design::qr::qr_code;
use crate::design::{
    INSET_TILE, Icon, Look, Tone, avatar, banner, button, c, card, footnote, group, icon, icon_btn,
    icon_tile, look, muted, row, section_title, small, text,
};
use crate::shell::nav;
use crate::shell::page::page;
use crate::shell::root::is_wide;

const INVITES: &str = "Invites";
const FRIEND: &str = "Invite a friend";

/// What the core says about this account's invites.
#[derive(Default)]
struct Counts {
    /// The codes, as far as they were read.
    codes: Vec<InviteCode>,
    /// Unused codes plus the codes the server would still make. `None`: not known yet.
    left: Option<u64>,
    /// The last read failed and nothing older is kept.
    failed: bool,
    loading: bool,
}

impl Counts {
    fn used(&self) -> usize {
        self.codes.iter().filter(|c| c.used).count()
    }

    fn take(&mut self, read: Result<(Vec<InviteCode>, u64), CoreError>) {
        self.loading = false;
        match read {
            Ok((codes, allowance)) => {
                let unused = codes.iter().filter(|c| !c.used).count() as u64;
                self.left = Some(unused + allowance);
                self.codes = codes;
                self.failed = false;
            }
            Err(_) => self.failed = self.codes.is_empty(),
        }
    }
}

/// Reads the codes (the core makes new ones up to the allowance, five unused at most), then
/// what the server would still allow.
async fn read(
    core: std::sync::Arc<songbird_session::Core>,
) -> Result<(Vec<InviteCode>, u64), CoreError> {
    let codes = core.invite_codes().await?;
    let allowance = core.invite_allowance().await?.allowance;
    Ok((codes, allowance))
}

// ------------------------------------------------------------------ Invites

struct InvitesPage {
    counts: Counts,
    /// Whether this device may share the personal link: only the main phone holds its key,
    /// so a computer shows the codes alone.
    has_link: bool,
}

/// Opens Invites.
pub fn open(_window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| {
        let mut page = InvitesPage {
            counts: Counts::default(),
            has_link: false,
        };
        page.load(cx);
        run(
            cx,
            |core| async move { core.my_invite_link().await.is_ok() },
            |this, has_link, cx| {
                this.has_link = has_link;
                cx.notify();
            },
        );
        page
    });
    nav::push(INVITES, view, cx);
}

impl InvitesPage {
    fn load(&mut self, cx: &mut Context<Self>) {
        if self.counts.loading {
            return;
        }
        self.counts.loading = true;
        cx.notify();
        run(cx, read, |this, read, cx| {
            this.counts.take(read);
            cx.notify();
        });
    }

    fn left_title(&self) -> SharedString {
        match self.counts.left {
            None => "Your invites".into(),
            Some(0) => "You've used all your invites".into(),
            Some(1) => "You can invite 1 more person".into(),
            Some(n) => format!("You can invite {n} more people").into(),
        }
    }

    fn joined_line(&self) -> SharedString {
        if self.counts.left.is_none() {
            return if self.counts.failed {
                "Couldn't check your invites.".into()
            } else {
                "Checking your invites…".into()
            };
        }
        match self.counts.used() {
            0 => "Nobody has joined with your invites yet.".into(),
            1 => "1 person joined with your invites.".into(),
            n => format!("{n} people joined with your invites.").into(),
        }
    }
}

/// "AAAA-BBBB-CCCC-" over "DDDD-EEEE-FFFF": a long code on two lines, split at a hyphen so
/// it still reads as one code.
fn two_lines(code: &str) -> (String, Option<String>) {
    let groups: Vec<&str> = code.split('-').collect();
    let half = groups.len().div_ceil(2);
    if half >= groups.len() {
        return (code.to_owned(), None);
    }
    let (first, second) = groups.split_at(half);
    (format!("{}-", first.join("-")), Some(second.join("-")))
}

/// One code: monospace (0 and O, 1 and I stay apart), whether it was used, and Copy while it
/// isn't.
fn code_row(i: usize, code: &InviteCode, narrow: bool, l: Look, cx: &App) -> AnyElement {
    let mono = cx.theme().mono_font_family.clone();
    let ink = if code.used {
        l.p.muted_foreground
    } else {
        l.p.foreground
    };
    let line = |content: String| {
        text(content, dt::font::BODY_DESKTOP, 20., ink)
            .font_family(mono.clone())
            .whitespace_nowrap()
    };
    let (first, second) = if narrow {
        two_lines(&code.code)
    } else {
        (code.code.clone(), None)
    };
    let state = if code.used { "Used" } else { "Not used yet" };
    let value = code.code.clone();
    let shared = format!(
        "Join me on Songbird, a private messenger. Use my invite code {} at https://songbird.chat/join",
        code.code
    );
    div()
        .min_h(px(l.m.row_h))
        .flex()
        .items_center()
        .gap_3()
        .px_4()
        .py_2()
        .child(icon_tile(
            if code.used { Icon::Check } else { Icon::Gift },
            l,
        ))
        .child(
            div()
                .id(("invite-code", i))
                .spoken(SharedString::from(format!(
                    "{}, {}",
                    code.code,
                    if code.used { "used" } else { "not used yet" }
                )))
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(line(first))
                .children(second.map(line))
                .child(text(state, dt::font::SMALL, 18., l.p.muted_foreground)),
        )
        .when(!code.used, |el| {
            el.child(
                icon_btn(
                    ("invite-copy", i),
                    Icon::Copy,
                    format!("Copy {}", code.code),
                )
                .ink(l.p.muted_foreground)
                .on_click(move |_, _, cx| copy(value.clone(), "Invite code copied", cx)),
            )
            .child(
                icon_btn(
                    ("invite-share", i),
                    Icon::Share,
                    format!("Share {}", code.code),
                )
                .ink(l.p.muted_foreground)
                .on_click(move |_, _, cx| share(shared.clone(), cx)),
            )
        })
        .into_any_element()
}

impl Render for InvitesPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let narrow = !is_wide(window);
        let weak = cx.weak_entity();
        let summary = card(l)
            .flex()
            .items_center()
            .gap_3()
            .child(icon_tile(Icon::Gift, l))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(card_heading(
                        "invites-left",
                        self.left_title(),
                        dt::font::TITLE,
                        FontWeight::SEMIBOLD,
                        l,
                    ))
                    .child(small(self.joined_line(), l)),
            );
        let codes: AnyElement = if !self.counts.codes.is_empty() {
            group(
                self.counts
                    .codes
                    .iter()
                    .enumerate()
                    .map(|(i, code)| code_row(i, code, narrow, l, cx))
                    .collect::<Vec<_>>(),
                INSET_TILE,
                l,
            )
            .into_any_element()
        } else if self.counts.failed {
            failed(
                "invites-retry",
                "Couldn't load your invite codes",
                move |_, _, cx| {
                    let _gone = weak.update(cx, |this, cx| this.load(cx));
                },
                l,
            )
            .into_any_element()
        } else if self.counts.left == Some(0) {
            footnote("You have no invite codes right now.", l).into_any_element()
        } else {
            loading(l, reduced(cx)).into_any_element()
        };
        let mut body = div()
            .flex()
            .flex_col()
            .child(div().px_4().pt_4().child(summary));
        if self.has_link {
            body = body
                .child(section_title("Your invite link", l))
                .child(group(
                    [row("invites-link", "Invite with your link")
                        .tile(Icon::Link)
                        .subtitle("When they join, a chat with you is waiting for them")
                        .chevron()
                        .on_click(|_, window, cx| open_friend(window, cx))
                        .into_any_element()],
                    INSET_TILE,
                    l,
                ));
        }
        let body = body
            .child(section_title("Your invite codes", l))
            .child(codes)
            .child(footnote(
                "Songbird is invite-only while in beta, so we can grow carefully and keep it fast. You can see whether a code was used, but never who used it.",
                l,
            ));
        page(INVITES, INVITES, Vec::new(), body, window, cx)
    }
}

// ------------------------------------------------------------------ Invite a friend

/// The personal link, as far as the core gave it.
enum Link {
    Loading,
    Ready(String),
    /// Why this device can't share it, in the core's words.
    Refused(SharedString),
}

struct FriendPage {
    model: Entity<AppModel>,
    link: Link,
    counts: Counts,
    _subscriptions: Vec<Subscription>,
}

/// Opens Invite a friend.
pub fn open_friend(_window: &mut Window, cx: &mut App) {
    let view = cx.new(|cx| {
        let model = model(cx);
        let subscriptions = vec![cx.observe(&model, |_, _, cx| cx.notify())];
        let mut page = FriendPage {
            model,
            link: Link::Loading,
            counts: Counts::default(),
            _subscriptions: subscriptions,
        };
        page.load(cx);
        page
    });
    nav::push(FRIEND, view, cx);
}

impl FriendPage {
    fn load(&mut self, cx: &mut Context<Self>) {
        self.link = Link::Loading;
        self.counts.loading = true;
        cx.notify();
        run(
            cx,
            |core| async move { core.my_invite_link().await },
            |this, link: Result<String, CoreError>, cx| {
                this.link = match link {
                    Ok(link) => Link::Ready(link),
                    Err(e) => Link::Refused(words(&e)),
                };
                cx.notify();
            },
        );
        run(cx, read, |this, read, cx| {
            this.counts.take(read);
            cx.notify();
        });
    }
}

impl Render for FriendPage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let (me, name) = {
            let model = self.model.read(cx);
            (model.me().unwrap_or_default(), model.profile.name.clone())
        };
        let mut column = div()
            .w_full()
            .px_4()
            .pt_6()
            .flex()
            .flex_col()
            .items_center()
            .gap_4()
            .child(avatar(me, &name, 64., l, cx));
        // The page's header already says "Invite a friend": the words under the avatar are
        // about the link, so they show only where this device has one to share.
        if !matches!(self.link, Link::Refused(_)) {
            column = column.child(
                muted(
                    "When a friend joins with your link, a chat with you is waiting. It uses an invite only once they sign up.",
                    l,
                )
                .max_w(px(420.))
                .text_center(),
            );
        }
        match &self.link {
            Link::Loading => column = column.child(loading(l, reduced(cx)).h(px(224.))),
            Link::Ready(link) => {
                let copied = link.clone();
                let shared = format!("Let's talk on Songbird, a private messenger: {link}");
                // The link carries this account's card: drawn for the person, never read out.
                column = column
                    .children(qr_code(link, 200., "QR code of your invite link", l))
                    .child(
                        div()
                            .max_w(px(420.))
                            .w_full()
                            .flex()
                            .items_center()
                            .gap_2()
                            .px_3()
                            .py_2()
                            .rounded(px(l.r.control))
                            .bg(c(l.p.muted))
                            .child(icon(Icon::Link, 16., l.p.muted_foreground))
                            .child(
                                text(link.clone(), dt::font::SMALL, 18., l.p.foreground)
                                    .flex_1()
                                    .min_w_0()
                                    .truncate(),
                            ),
                    )
                    .child(
                        div()
                            .flex()
                            .gap_3()
                            .child(
                                button("friend-copy", "Copy link")
                                    .icon(Icon::Copy)
                                    .on_click(move |_, _, cx| {
                                        copy(copied.clone(), "Link copied", cx)
                                    }),
                            )
                            .child(
                                button("friend-share", "Share…")
                                    .primary()
                                    .icon(Icon::Share)
                                    .on_click(move |_, _, cx| share(shared.clone(), cx)),
                            ),
                    );
            }
            Link::Refused(why) => {
                column = column
                    .child(div().max_w(px(420.)).w_full().child(banner(
                        Tone::Info,
                        Icon::Info,
                        why.clone(),
                        l,
                    )))
                    .child(
                        muted(
                            "From this computer, invite a friend with one of your invite codes.",
                            l,
                        )
                        .max_w(px(420.))
                        .text_center(),
                    )
                    .child(
                        button("friend-codes", "Your invite codes")
                            .primary()
                            .icon(Icon::Gift)
                            .on_click(|_, window, cx| {
                                // Back to Invites when that is where this page came from.
                                if nav::state(cx).read(cx).has(INVITES) {
                                    nav::pop(cx);
                                } else {
                                    open(window, cx);
                                }
                            }),
                    );
            }
        }
        if let Some(left) = self.counts.left {
            column = column.child(small(
                if left == 1 {
                    "1 invite left".to_owned()
                } else {
                    format!("{left} invites left")
                },
                l,
            ));
        } else if self.counts.failed {
            column = column.child(small("Couldn't check your invites.", l));
        }
        page(FRIEND, FRIEND, Vec::new(), column, window, cx)
    }
}

#[cfg(test)]
mod tests {
    use super::two_lines;

    #[test]
    fn a_long_code_splits_at_a_hyphen() {
        assert_eq!(
            two_lines("AAAA-BBBB-CCCC-DDDD-EEEE-FFFF"),
            (
                "AAAA-BBBB-CCCC-".to_owned(),
                Some("DDDD-EEEE-FFFF".to_owned())
            )
        );
        assert_eq!(
            two_lines("AAAA-BBBB-CCCC"),
            ("AAAA-BBBB-".to_owned(), Some("CCCC".to_owned()))
        );
        assert_eq!(two_lines("AAAA"), ("AAAA".to_owned(), None));
    }
}
