//! The call over the window (NSH's `features/calls/surface.rs`, `ringing.rs`): the card of a
//! call ringing here, the microphone explainer, the call screen and the call in its corner.
//! A window narrower than 760 points gets the full-window forms.

use std::collections::HashMap;
use std::sync::Arc;
use std::time::Duration;

use gpui_kit::{
    Animation, AnimationExt as _, AnyElement, App, AppContext as _, Context, Div, Entity,
    FocusHandle, FontWeight, Global, KeyDownEvent, RenderImage, Role, SharedString, Stateful,
    Subscription, Window, WindowControlArea, div, ease_out_quint, prelude::*, px,
};
use songbird_design_tokens as dt;
use songbird_session::{CallPhase, CallState, LiveElsewhere, LobbyGuest};

use super::parts::{Fill, call_btn, call_icon_btn, call_pill, captioned, on_call, status_line};
use super::state::{self, Center, Sheet, Surface, center};
use super::system::{self, Access};
use super::{sheets, stage};
use crate::core::model::{AppModel, model};
use crate::design::parts::Spoken as _;
use crate::design::{
    Icon, Look, Tone, avatar, banner, button, c, heading, icon, look, muted, popup, shadow, text,
    wash,
};
use crate::shell::nav;
use crate::shell::root::{is_wide, pane_top};

/// Someone in the call, as a tile and the participants' list show them.
#[derive(Clone)]
pub struct Person {
    /// Their identity in the room.
    pub identity: String,
    /// The account behind it, once known.
    pub account: Option<[u8; 16]>,
    /// The name to show.
    pub name: String,
    /// Their microphone is muted.
    pub muted: bool,
    /// Their hand is raised.
    pub hand: bool,
    /// Their media decrypts.
    pub decrypting: bool,
    /// The name is their own word (a call link's card) and they aren't someone this account
    /// knows.
    pub unverified: bool,
}

/// What one draw of the call layer shows: the call's state, read once.
#[derive(Clone)]
pub struct Seen {
    /// The call.
    pub call: CallState,
    /// Seconds connected.
    pub secs: u64,
    /// The call's name: the person, the group, or the link's name.
    pub title: String,
    /// The chat whose picture stands for the call.
    pub chat: [u8; 16],
    /// A group's or a link's call.
    pub group: bool,
    /// The others.
    pub people: Vec<Person>,
    /// Who waits in the lobby, with the names to show.
    pub waiting: Vec<(LobbyGuest, String)>,
    /// This account, and its name.
    pub me: ([u8; 16], String),
    /// The sheet open.
    pub sheet: Option<Sheet>,
    /// This device's camera is on.
    pub camera_on: bool,
    /// This device shares its screen (`false`) or a window (`true`).
    pub sharing: Option<bool>,
    /// The speaker shows big.
    pub speaker_view: bool,
    /// The others' video.
    pub feeds: HashMap<(String, bool), Arc<RenderImage>>,
    /// This device's camera.
    pub own: Option<Arc<RenderImage>>,
    /// Who speaks.
    pub speaking: Vec<String>,
    /// This device's level.
    pub level: u8,
    /// The devices chosen.
    pub chosen: (Option<String>, Option<String>, Option<String>),
    /// The window is wide enough for the desktop forms.
    pub wide: bool,
    /// The person asked for less motion.
    pub still: bool,
    /// The window's top band (the traffic lights on macOS).
    pub top: f32,
    /// This account's other devices, for "Move to…".
    pub others: Option<Result<Vec<songbird_session::DeviceInfo>, String>>,
}

impl Seen {
    /// The line under the call's name.
    #[must_use]
    pub fn status(&self) -> String {
        status_line(&self.call, self.secs)
    }

    /// The call is over.
    #[must_use]
    pub fn ended(&self) -> bool {
        matches!(self.call.phase, CallPhase::Ended(_))
    }

    /// The call is connected.
    #[must_use]
    pub fn connected(&self) -> bool {
        self.call.phase == CallPhase::Connected
    }

    /// Someone's video shows, or this device's.
    #[must_use]
    pub fn any_video(&self) -> bool {
        self.camera_on || !self.feeds.is_empty()
    }
}

impl Center {
    /// The call as one draw shows it.
    fn seen(&mut self, window: &Window, cx: &mut Context<Self>) -> Option<Seen> {
        let call = self.call.clone()?;
        let model = model(cx);
        let (me, my_name, still, known): ([u8; 16], String, bool, Vec<String>) = {
            let m = model.read(cx);
            (
                m.me().unwrap_or_default(),
                m.profile.name.clone(),
                !m.settings.animations,
                m.contacts.iter().map(|c| c.id.clone()).collect(),
            )
        };
        let group = call.group.is_some() || call.link.is_some();
        let chat = call.group.or(call.peer).unwrap_or(call.id);
        let title = match (&call.link, call.group, call.peer) {
            (Some(link), _, _) if !link.title.is_empty() => link.title.clone(),
            (Some(_), _, _) => "Songbird call".to_owned(),
            (None, Some(group), _) => self
                .name(group, cx)
                .unwrap_or_else(|| "Group call".to_owned()),
            (None, None, Some(peer)) => self
                .name(peer, cx)
                .unwrap_or_else(|| "Songbird user".to_owned()),
            (None, None, None) => "Songbird call".to_owned(),
        };
        let people = call
            .participants
            .iter()
            .map(|p| {
                let has_chat = p.account.is_some_and(|a| model.read(cx).chat(a).is_some());
                let saved = p.account.is_some_and(|a| known.contains(&nav::hex(&a)));
                let name = p
                    .account
                    .and_then(|a| self.name(a, cx))
                    .or_else(|| p.name.clone().filter(|n| !n.is_empty()))
                    .unwrap_or_else(|| "Someone".to_owned());
                Person {
                    identity: p.identity.clone(),
                    account: p.account,
                    name,
                    muted: p.muted,
                    hand: p.hand,
                    decrypting: p.decrypting,
                    unverified: call.link.is_some() && !has_chat && !saved,
                }
            })
            .collect();
        let waiting = call
            .link
            .as_ref()
            .map(|link| {
                link.waiting
                    .iter()
                    .map(|guest| {
                        let name = if guest.name.is_empty() {
                            self.name(guest.account, cx)
                                .unwrap_or_else(|| "Someone".to_owned())
                        } else {
                            guest.name.clone()
                        };
                        (guest.clone(), name)
                    })
                    .collect()
            })
            .unwrap_or_default();
        Some(Seen {
            secs: self.secs(),
            title,
            chat,
            group,
            people,
            waiting,
            me: (me, my_name),
            sheet: self.sheet,
            camera_on: self.camera_on,
            sharing: self.sharing,
            speaker_view: self.speaker_view,
            feeds: self.feeds.clone(),
            own: self.own.clone(),
            speaking: self.speaking.clone(),
            level: self.level,
            chosen: (
                self.mic_id.clone(),
                self.camera_id.clone(),
                self.speaker_id.clone(),
            ),
            wide: is_wide(window),
            still,
            top: pane_top(window),
            others: self.others.clone(),
            call,
        })
    }
}

/// The call layer's view: it follows the call's state, so a video frame or a tick of the
/// clock draws the layer again, not the whole window.
pub struct Layer {
    center: Entity<Center>,
    model: Entity<AppModel>,
    _follow: Vec<Subscription>,
}

struct Shared(Entity<Layer>);

impl Global for Shared {}

/// Starts following calls.
pub fn install(cx: &mut App) {
    state::install(cx);
    let layer = cx.new(|cx| {
        let (center, model) = (center(cx), model(cx));
        let follow = vec![
            cx.observe(&center, |_, _, cx| cx.notify()),
            cx.observe(&model, |_, _, cx| cx.notify()),
        ];
        Layer {
            center,
            model,
            _follow: follow,
        }
    });
    cx.set_global(Shared(layer));
}

/// The call over the window's content, when there is one.
pub fn layer(_window: &mut Window, cx: &mut App) -> Option<AnyElement> {
    if center(cx).read(cx).surface() == Surface::Nothing && model(cx).read(cx).elsewhere.is_none() {
        return None;
    }
    Some(cx.global::<Shared>().0.clone().into_any_element())
}

/// The arrival of a card: it fades in and rises `rise` points. At once with less motion.
fn arrive(el: Div, key: &'static str, rise: f32, still: bool) -> AnyElement {
    if still {
        return el.into_any_element();
    }
    el.with_animation(
        key,
        Animation::new(Duration::from_secs_f32(dt::motion::SLOW / 1000.))
            .with_easing(ease_out_quint()),
        move |el, t| el.opacity(t).mt(px(rise * (1. - t))),
    )
    .into_any_element()
}

/// The ring around a picture while a call rings: it grows and fades, every 1.8 s. Still with
/// less motion.
pub fn pulsing(picture: Div, size: f32, on: bool, still: bool, l: Look) -> Div {
    let frame = size * 1.5;
    let mut holder = div()
        .relative()
        .size(px(frame))
        .flex()
        .flex_none()
        .items_center()
        .justify_center();
    if on && !still {
        holder = holder.child(
            div()
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .child(
                    div()
                        .rounded_full()
                        .bg(wash(l.p.call_foreground, 0.22))
                        .with_animation(
                            "ring-pulse",
                            Animation::new(Duration::from_millis(1800)).repeat(),
                            move |ring, t| {
                                ring.size(px(size * (1. + 0.4 * t))).opacity(0.9 * (1. - t))
                            },
                        ),
                ),
        );
    }
    holder.child(picture)
}

/// "End-to-end encrypted", with its lock.
fn lock_line(words: &'static str, l: Look) -> Stateful<Div> {
    div()
        .id("call-lock")
        .spoken(words)
        .flex()
        .items_center()
        .gap(px(6.))
        .child(icon(Icon::Lock, 12., l.p.call_foreground.opacity(0.65)))
        .child(text(
            words,
            dt::font::CAPTION,
            16.,
            l.p.call_foreground.opacity(0.65),
        ))
}

/// The three answers to a ringing call.
fn answers(size: f32, l: Look) -> Div {
    div()
        .flex()
        .items_start()
        .justify_around()
        .child(captioned(
            call_btn(
                "call-decline",
                Icon::PhoneOff,
                "Decline",
                size,
                Fill::Decline,
                l,
            )
            .on_click(|_, _, cx| state::decline(cx)),
            "Decline",
            l,
        ))
        .children(system::CAMERA.then(|| {
            captioned(
                call_btn(
                    "call-answer-video",
                    Icon::Video,
                    "Answer with video",
                    size,
                    Fill::Off,
                    l,
                )
                .on_click(|_, _, cx| state::answer(true, cx)),
                "Answer with video",
                l,
            )
        }))
        .child(captioned(
            call_btn("call-answer", Icon::Phone, "Answer", size, Fill::Accept, l)
                .on_click(|_, _, cx| state::answer(false, cx)),
            "Answer",
            l,
        ))
}

/// A call ringing here (CL-3): a card in the window's corner, or the whole of a narrow
/// window. It stays for the call's last line when it was never answered here.
fn ringing(seen: &Seen, l: Look, cx: &mut App) -> AnyElement {
    let rings = seen.call.phase == CallPhase::Incoming;
    let lock = if seen.group {
        "Group call · End-to-end encrypted"
    } else {
        "End-to-end encrypted"
    };
    let spoken: SharedString = if rings {
        format!("{} is calling", seen.title).into()
    } else {
        format!("{}, {}", seen.title, seen.status()).into()
    };
    let name = text(
        seen.title.clone(),
        dt::font::TITLE,
        22.,
        l.p.call_foreground,
    )
    .font_weight(FontWeight::SEMIBOLD)
    .truncate();
    let status = on_call(
        "call-status",
        seen.status(),
        dt::font::BODY_DESKTOP,
        20.,
        0.8,
        l,
    );
    if !seen.wide {
        return div()
            .id("call-ringing")
            .role(Role::Alert)
            .aria_label(spoken)
            .absolute()
            .inset_0()
            .occlude()
            .bg(c(l.p.call_bg))
            .flex()
            .flex_col()
            .items_center()
            .px_6()
            .pb_10()
            .child(div().flex_1())
            .child(pulsing(
                avatar(seen.chat, &seen.title, 112., l, cx),
                112.,
                rings,
                seen.still,
                l,
            ))
            .child(
                text(
                    seen.title.clone(),
                    dt::font::DISPLAY,
                    34.,
                    l.p.call_foreground,
                )
                .font_weight(FontWeight::SEMIBOLD)
                .text_center()
                .mt_4(),
            )
            .child(status.mt_2())
            .child(div().mt_3().child(lock_line(lock, l)))
            .child(div().flex_1())
            .children(rings.then(|| div().w_full().max_w(px(360.)).child(answers(64., l))))
            .into_any_element();
    }
    let card = div()
        .w(px(360.))
        .p_4()
        .flex()
        .flex_col()
        .gap_4()
        .rounded(px(l.r.card))
        .bg(c(l.p.call_bg))
        .border_1()
        .border_color(wash(l.p.call_foreground, 0.14))
        .shadow(shadow(l.p.foreground, 0.28, 12., 32.))
        .child(
            div()
                .flex()
                .items_center()
                .gap_3()
                .child(pulsing(
                    avatar(seen.chat, &seen.title, 48., l, cx),
                    48.,
                    rings,
                    seen.still,
                    l,
                ))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .child(name)
                        .child(status)
                        .child(lock_line(lock, l)),
                ),
        )
        .children(rings.then(|| answers(48., l)));
    div()
        .id("call-ringing")
        .role(Role::Alert)
        .aria_label(spoken)
        .absolute()
        .right(px(20.))
        .bottom(px(20.))
        .occlude()
        .child(arrive(card, "call-ringing-in", 12., seen.still))
        .into_any_element()
}

/// Who a call going on on another device is with: the person, the group, or the link's name.
fn on_what(live: &LiveElsewhere, center: &mut Center, cx: &mut Context<Center>) -> Option<String> {
    if let Some(name) = live.link_name.clone().filter(|n| !n.is_empty()) {
        return Some(name);
    }
    live.group.or(live.peer).and_then(|id| center.name(id, cx))
}

/// What names the device a call goes on on: its name, or "another device".
fn device_words(live: &LiveElsewhere) -> String {
    if live.device_name.is_empty() {
        "another device".to_owned()
    } else {
        live.device_name.clone()
    }
}

/// The quiet bar of a call going on on another of this account's devices (D-0319): "On a call
/// with Mara on your iPhone · Switch here".
fn bar(live: &LiveElsewhere, who: &Option<String>, top: f32, still: bool, l: Look) -> AnyElement {
    let device = device_words(live);
    let words = match who {
        Some(who) => format!("On a call with {who} on {device}"),
        None => format!("On a call on {device}"),
    };
    let glyph = if live.video { Icon::Video } else { Icon::Phone };
    let pill = popup(l, 999.)
        .id("call-elsewhere")
        .role(Role::Status)
        .aria_label(SharedString::from(format!("{words}. Switch here")))
        .occlude()
        .flex()
        .items_center()
        .gap_3()
        .pl_4()
        .pr_1()
        .py_1()
        .max_w(px(560.))
        .child(icon(glyph, 16., l.p.primary))
        .child(
            text(words, dt::font::SMALL, 18., l.p.foreground)
                .truncate()
                .min_w_0()
                .flex_shrink(1.),
        )
        .child(
            button("call-switch-here", "Switch here")
                .primary()
                .small()
                .on_click(|_, _, cx| state::switch_here(cx)),
        );
    // In the band the traffic lights sit in, where it hides nothing (over the panes it covered
    // the chat's name); at the bottom, above the composer, where there is no such band.
    let in_band = top >= 36.;
    let holder = if in_band {
        div()
            .absolute()
            .top(px(4.))
            .left(px(80.))
            .right(px(12.))
            .h(px(32.))
    } else {
        div().absolute().bottom(px(88.)).left_0().right_0()
    };
    holder
        .flex()
        .items_center()
        .justify_center()
        .px_6()
        .child(arrive(
            div().child(pill.when(in_band, |el| el.h(px(32.)).py_0())),
            "call-elsewhere-in",
            -8.,
            still,
        ))
        .into_any_element()
}

/// The card of a call another of this account's devices asks this one to carry on ("Move
/// to…" there): it rings softly, "Continue the call from {device}".
fn asked(
    live: &LiveElsewhere,
    who: &Option<String>,
    still: bool,
    l: Look,
    cx: &mut App,
) -> AnyElement {
    let device = device_words(live);
    let title = format!("Continue the call from {device}");
    let under = match who {
        Some(who) => format!("With {who} · End-to-end encrypted"),
        None => "End-to-end encrypted".to_owned(),
    };
    let chat = live.group.or(live.peer).unwrap_or(live.call);
    let picture = avatar(chat, who.as_deref().unwrap_or("Songbird call"), 40., l, cx);
    let card = popup(l, l.r.card)
        .id("call-continue")
        .role(Role::Alert)
        .aria_label(SharedString::from(format!("{title}. {under}")))
        .occlude()
        .w(px(360.))
        .max_w_full()
        .p_4()
        .flex()
        .flex_col()
        .gap_4()
        .child(
            div().flex().items_center().gap_3().child(picture).child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(
                        text(title, dt::font::BODY_DESKTOP, 20., l.p.foreground)
                            .font_weight(FontWeight::SEMIBOLD),
                    )
                    .child(text(under, dt::font::SMALL, 18., l.p.muted_foreground).truncate()),
            ),
        )
        .child(
            div()
                .flex()
                .justify_end()
                .gap_2()
                .child(
                    button("call-continue-not-now", "Not now")
                        .ghost()
                        .on_click(|_, _, cx| state::not_now(cx)),
                )
                .child(
                    button("call-continue-pick-up", "Pick up")
                        .primary()
                        .icon(if live.video { Icon::Video } else { Icon::Phone })
                        .on_click(|_, _, cx| state::switch_here(cx)),
                ),
        );
    div()
        .absolute()
        .right(px(20.))
        .bottom(px(20.))
        .child(arrive(div().child(card), "call-continue-in", 12., still))
        .into_any_element()
}

/// The microphone explainer (CL-4): before a call out, while the system hasn't allowed the
/// microphone. It reads the system's own answer each time it draws.
fn explainer(focus: &FocusHandle, l: Look) -> AnyElement {
    let denied = system::mic_access() == Access::Denied;
    let card = popup(l, l.r.sheet)
        .id("mic-explainer")
        .role(Role::Dialog)
        .aria_label("Microphone access")
        .track_focus(focus)
        .on_key_down(|event: &KeyDownEvent, _, cx| {
            if event.keystroke.key == "escape" {
                state::mic_not_now(cx);
                cx.stop_propagation();
            }
        })
        .on_click(|_, _, cx| cx.stop_propagation())
        .w(px(420.))
        .max_w_full()
        .p_6()
        .flex()
        .flex_col()
        .gap_4()
        .child(
            div()
                .size(px(56.))
                .rounded_full()
                .bg(c(l.p.accent))
                .flex()
                .items_center()
                .justify_center()
                .child(icon(Icon::Mic, 26., l.p.primary)),
        )
        .child(
            heading("Songbird needs your microphone for calls", l)
                .text_size(px(dt::font::HEADING))
                .line_height(px(26.))
                .font_weight(FontWeight::SEMIBOLD),
        )
        .child(muted(
            "Your computer will ask you to allow it. Songbird uses the microphone only while you're in a call, and calls are end-to-end encrypted.",
            l,
        ))
        .children(denied.then(|| {
            banner(
                Tone::Info,
                Icon::HelpCircle,
                "Microphone access is off. Open your computer's privacy settings, allow Songbird to use the microphone, then press Continue.",
                l,
            )
        }))
        .child(
            div()
                .flex()
                .justify_end()
                .gap_2()
                .child(button("mic-not-now", "Not now").ghost().on_click(|_, _, cx| state::mic_not_now(cx)))
                .child(button("mic-continue", "Continue").primary().on_click(|_, _, cx| state::mic_continue(cx))),
        );
    div()
        .id("mic-scrim")
        .absolute()
        .inset_0()
        .occlude()
        .bg(c(l.p.overlay))
        .flex()
        .items_center()
        .justify_center()
        .p_6()
        .on_click(|_, _, cx| state::mic_not_now(cx))
        .child(card)
        .into_any_element()
}

/// A notice over the stage: a line, and what can be done about it.
fn notice(id: &'static str, words: String, strong: bool, actions: Vec<AnyElement>, l: Look) -> Div {
    let (plate, ink) = if strong {
        (c(l.p.primary), l.p.primary_foreground)
    } else {
        (wash(l.p.call_foreground, 0.1), l.p.call_foreground)
    };
    let words: SharedString = words.into();
    div()
        .min_h(px(40.))
        .px_3()
        .py_1()
        .flex()
        .flex_wrap()
        .items_center()
        .gap_2()
        .rounded(px(l.r.card))
        .bg(plate)
        .child(
            div()
                .id(id)
                .spoken(words.clone())
                .text_size(px(dt::font::SMALL))
                .line_height(px(18.))
                .font_weight(FontWeight::MEDIUM)
                .text_color(c(ink))
                .child(words),
        )
        .children(actions)
}

/// What the call says over its stage (CL-8): sharing, the lobby, raised hands, less data.
fn notices(seen: &Seen, l: Look) -> Option<Div> {
    let mut out: Vec<Div> = Vec::new();
    if let Some(window) = seen.sharing {
        let words = if window {
            "You are sharing a window"
        } else {
            "You are sharing your screen"
        };
        let stop = call_pill("stop-sharing", None, "Stop sharing", l)
            .h(px(32.))
            .on_click(|_, _, cx| state::stop_sharing(cx))
            .into_any_element();
        out.push(notice(
            "notice-sharing",
            words.to_owned(),
            true,
            vec![stop],
            l,
        ));
    }
    if seen.call.link.as_ref().is_some_and(|link| link.admin) && !seen.waiting.is_empty() {
        let words = match seen.waiting.as_slice() {
            [(_, name)] => format!("{name} wants to join"),
            more => format!("{} people waiting", more.len()),
        };
        let actions = if let [(guest, name)] = seen.waiting.as_slice() {
            let handle = guest.handle;
            vec![
                call_pill("lobby-deny", None, "Deny", l)
                    .aria_label(format!("Deny {name}"))
                    .h(px(32.))
                    .on_click(move |_, _, cx| state::admit(handle, false, cx))
                    .into_any_element(),
                call_pill("lobby-admit", None, "Admit", l)
                    .aria_label(format!("Admit {name}"))
                    .h(px(32.))
                    .on_click(move |_, _, cx| state::admit(handle, true, cx))
                    .into_any_element(),
            ]
        } else {
            vec![
                call_pill("lobby-review", None, "Review", l)
                    .h(px(32.))
                    .on_click(|_, _, cx| state::show_sheet(Some(Sheet::Participants), cx))
                    .into_any_element(),
            ]
        };
        out.push(notice("notice-lobby", words, false, actions, l));
    }
    let hands: Vec<&str> = seen
        .people
        .iter()
        .filter(|p| p.hand)
        .map(|p| p.name.as_str())
        .collect();
    if !hands.is_empty() {
        out.push(notice(
            "notice-hands",
            format!("{} raised a hand", hands.join(", ")),
            false,
            Vec::new(),
            l,
        ));
    }
    if seen.call.low_data && seen.connected() {
        out.push(notice(
            "notice-data",
            "Using less data".to_owned(),
            false,
            Vec::new(),
            l,
        ));
    }
    (!out.is_empty()).then(|| {
        div()
            .flex()
            .flex_col()
            .flex_none()
            .items_center()
            .gap_2()
            .px_3()
            .pb_2()
            .children(out)
    })
}

/// The call screen's top bar: Minimise, the call's name (a group's) over the lock line that
/// opens "Verify this call", and a group's views and participants.
fn top_bar(seen: &Seen, l: Look) -> Div {
    let lane = if seen.wide { 132. } else { 44. };
    let left = div()
        .w(px(lane))
        .flex()
        .flex_none()
        .children((!seen.ended()).then(|| {
            if seen.wide {
                call_pill("call-minimise", Some(Icon::Minimize), "Minimise", l)
                    .on_click(|_, _, cx| state::minimise(cx))
            } else {
                call_icon_btn("call-minimise", Icon::Minimize, "Minimise", 36., l)
                    .on_click(|_, _, cx| state::minimise(cx))
            }
        }));
    let centre = div()
        .flex_1()
        .min_w_0()
        .flex()
        .flex_col()
        .items_center()
        .gap(px(2.))
        .children(seen.group.then(|| {
            on_call(
                "call-title",
                seen.title.clone(),
                dt::font::TITLE,
                22.,
                1.,
                l,
            )
            .font_weight(FontWeight::SEMIBOLD)
            .max_w_full()
            .truncate()
        }))
        .child(
            div()
                .id("call-verify")
                .role(Role::Button)
                .aria_label("End-to-end encrypted. Verify this call")
                .h(px(24.))
                .px_2()
                .flex()
                .items_center()
                .gap(px(6.))
                .rounded_full()
                .focusable()
                .tab_stop(true)
                .cursor_pointer()
                .hover(move |s| s.bg(wash(l.p.call_foreground, 0.1)))
                .focus_visible(move |s| s.bg(wash(l.p.call_foreground, 0.16)))
                .on_click(|_, _, cx| state::show_sheet(Some(Sheet::Verify), cx))
                .child(icon(Icon::Lock, 13., l.p.call_foreground.opacity(0.8)))
                .child(
                    text(
                        "End-to-end encrypted",
                        dt::font::CAPTION,
                        16.,
                        l.p.call_foreground.opacity(0.8),
                    )
                    .font_weight(FontWeight::MEDIUM),
                ),
        );
    let right = div()
        .w(px(lane))
        .flex()
        .flex_none()
        .justify_end()
        .gap_1()
        .children((seen.group && seen.wide && seen.connected()).then(|| {
            if seen.speaker_view {
                call_icon_btn("call-view", Icon::Grid, "Grid view", 36., l)
            } else {
                call_icon_btn("call-view", Icon::SpeakerView, "Speaker view", 36., l)
            }
            .on_click(|_, _, cx| state::toggle_speaker_view(cx))
        }))
        .children((seen.group && !seen.ended()).then(|| {
            call_icon_btn(
                "call-people",
                Icon::Users,
                format!("Participants, {}", seen.people.len() + 1),
                36.,
                l,
            )
            .on_click(|_, _, cx| state::show_sheet(Some(Sheet::Participants), cx))
        }));
    div()
        .flex()
        .flex_none()
        .items_center()
        .gap_2()
        .px_3()
        .py_2()
        .child(left)
        .child(centre)
        .child(right)
}

/// The call's controls (CL-7): 56pt circles on a wide window; five 64pt ones with captions
/// on a narrow one. An ended call has none.
fn controls(seen: &Seen, l: Look) -> Div {
    if seen.ended() {
        return div().h(px(96.)).flex_none();
    }
    let call = &seen.call;
    let size = if seen.wide { 56. } else { 64. };
    let with_video = system::CAMERA && !(seen.group && !call.video);
    let can_share = seen.connected() && !(seen.group && !call.video);
    let mute = call_btn(
        "call-mute",
        if call.muted { Icon::MicOff } else { Icon::Mic },
        if call.muted { "Unmute" } else { "Mute" },
        size,
        if call.muted { Fill::On } else { Fill::Off },
        l,
    )
    .on_click(|_, _, cx| state::toggle_mute(cx));
    let camera = with_video.then(|| {
        call_btn(
            "call-camera",
            if seen.camera_on {
                Icon::Video
            } else {
                Icon::VideoOff
            },
            if seen.camera_on {
                "Turn camera off"
            } else {
                "Turn camera on"
            },
            size,
            if seen.camera_on { Fill::On } else { Fill::Off },
            l,
        )
        .on_click(|_, _, cx| state::toggle_camera(cx))
    });
    let sharing = seen.sharing.is_some();
    let share = can_share.then(|| {
        call_btn(
            "call-share",
            Icon::ScreenShare,
            if sharing {
                "Stop sharing"
            } else {
                "Share screen"
            },
            size,
            if sharing { Fill::On } else { Fill::Off },
            l,
        )
        .on_click(move |_, _, cx| {
            if sharing {
                state::stop_sharing(cx);
            } else {
                state::show_sheet(Some(Sheet::Share), cx);
            }
        })
    });
    let more = call_btn(
        "call-more",
        Icon::MoreHorizontal,
        "More",
        size,
        Fill::Off,
        l,
    )
    .on_click(|_, _, cx| state::show_sheet(Some(Sheet::More), cx));
    let end = call_btn(
        "call-end",
        Icon::PhoneOff,
        "End call",
        size,
        Fill::Decline,
        l,
    )
    .on_click(|_, _, cx| state::hang_up(cx));
    let bar = div()
        .flex()
        .flex_none()
        .flex_wrap()
        .items_start()
        .justify_center()
        .gap_3()
        .px_3()
        .pt_3()
        .pb_5();
    if !seen.wide {
        return bar
            .children(share.map(|b| captioned(b, "Share", l)))
            .children(camera.map(|b| captioned(b, "Camera", l)))
            .child(captioned(mute, "Mute", l))
            .child(captioned(more, "More", l))
            .child(captioned(end, "End", l));
    }
    let hand = (seen.group && seen.connected()).then(|| {
        call_btn(
            "call-hand",
            Icon::Hand,
            if call.hand {
                "Lower hand"
            } else {
                "Raise hand"
            },
            size,
            if call.hand { Fill::On } else { Fill::Off },
            l,
        )
        .on_click(|_, _, cx| state::toggle_hand(cx))
    });
    let devices = call_btn(
        "call-devices",
        Icon::Sliders,
        "Audio and video settings",
        size,
        Fill::Off,
        l,
    )
    .on_click(|_, _, cx| state::show_sheet(Some(Sheet::Devices), cx));
    bar.child(mute)
        .children(camera)
        .children(share)
        .children(hand)
        .child(devices)
        .child(more)
        .child(div().w(px(8.)))
        .child(end)
}

/// The call screen (CL-5): the top bar, what the call says, the stage, the controls, and the
/// sheet over them. It takes the keyboard: M mutes, V turns the camera, Escape closes the
/// sheet or else puts the call in its corner (CL-14).
fn panel(seen: &Seen, focus: &FocusHandle, l: Look, cx: &mut App) -> AnyElement {
    let sheet_open = seen.sheet.is_some();
    let live = !seen.ended();
    let mut body = div()
        .id("call")
        .role(Role::Dialog)
        .aria_label("Call")
        .track_focus(focus)
        .on_key_down(move |event: &KeyDownEvent, _, cx| {
            let stroke = &event.keystroke;
            let m = stroke.modifiers;
            if m.control || m.alt || m.platform || m.function {
                return;
            }
            match stroke.key.as_str() {
                "escape" if sheet_open => state::show_sheet(None, cx),
                "escape" => state::minimise(cx),
                "m" if live && !m.shift => state::toggle_mute(cx),
                "v" if live && !m.shift => state::toggle_camera(cx),
                _ => return,
            }
            cx.stop_propagation();
        })
        .absolute()
        .inset_0()
        .occlude()
        .bg(c(l.p.call_bg))
        .flex()
        .flex_col()
        .pt(px(seen.top - 12.));
    if seen.top > 12. {
        // The band the traffic lights sit in still drags the window.
        body = body.child(
            div()
                .absolute()
                .top_0()
                .left_0()
                .right_0()
                .h(px(seen.top - 2.))
                .window_control_area(WindowControlArea::Drag),
        );
    }
    body.child(top_bar(seen, l))
        .children(notices(seen, l))
        .child(div().flex_1().min_h_0().child(stage::stage(seen, l, cx)))
        .child(controls(seen, l))
        .children(sheets::sheet(seen, l, cx))
        .into_any_element()
}

/// The call in its corner (CL-5): who, how long, and the few controls that matter; on a
/// narrow window, a bar across the top that brings the call back.
fn mini(seen: &Seen, l: Look, cx: &mut App) -> AnyElement {
    let status = seen.status();
    if !seen.wide {
        let words: SharedString = format!("Return to call · {status}").into();
        // In the band the traffic lights sit in, beside them, where it hides nothing; at the
        // bottom, over the destination bar's top edge, where there is no such band.
        let in_band = seen.top >= 36.;
        let holder = if in_band {
            div().absolute().top(px(4.)).left(px(80.)).right(px(12.))
        } else {
            div()
                .absolute()
                .bottom(px(72.))
                .left(px(12.))
                .right(px(12.))
        };
        return holder
            .child(
                div()
                    .id("call-return")
                    .role(Role::Button)
                    .aria_label(words.clone())
                    .occlude()
                    .h(px(if in_band { 32. } else { 40. }))
                    .px_4()
                    .flex()
                    .items_center()
                    .justify_center()
                    .gap_2()
                    .rounded_full()
                    .bg(c(l.p.call_accept))
                    .focusable()
                    .tab_stop(true)
                    .cursor_pointer()
                    .hover(|s| s.opacity(0.9))
                    .on_click(|_, _, cx| state::restore(cx))
                    .child(icon(Icon::Phone, 16., l.p.call_foreground))
                    .child(
                        text(words, dt::font::SMALL, 18., l.p.call_foreground)
                            .font_weight(FontWeight::SEMIBOLD)
                            .truncate(),
                    ),
            )
            .into_any_element();
    }
    let call = &seen.call;
    let card = div()
        .w(px(320.))
        .p_3()
        .flex()
        .flex_col()
        .gap_3()
        .rounded(px(l.r.card))
        .bg(c(l.p.call_bg))
        .border_1()
        .border_color(wash(l.p.call_foreground, 0.14))
        .shadow(shadow(l.p.foreground, 0.28, 12., 32.))
        .child(
            div()
                .flex()
                .items_center()
                .gap_3()
                .child(avatar(seen.chat, &seen.title, 48., l, cx))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap(px(2.))
                        .child(
                            on_call(
                                "mini-title",
                                seen.title.clone(),
                                dt::font::BODY_DESKTOP,
                                20.,
                                1.,
                                l,
                            )
                            .font_weight(FontWeight::SEMIBOLD)
                            .truncate(),
                        )
                        .child(
                            div()
                                .flex()
                                .items_center()
                                .gap(px(6.))
                                .child(icon(Icon::Lock, 12., l.p.call_foreground.opacity(0.75)))
                                .child(on_call(
                                    "mini-status",
                                    status,
                                    dt::font::SMALL,
                                    18.,
                                    0.75,
                                    l,
                                )),
                        )
                        .children(seen.sharing.is_some().then(|| {
                            on_call(
                                "mini-sharing",
                                "Sharing your screen",
                                dt::font::CAPTION,
                                16.,
                                0.85,
                                l,
                            )
                            .font_weight(FontWeight::MEDIUM)
                        }))
                        .children(seen.group.then(|| {
                            on_call("mini-group", "Group call", dt::font::CAPTION, 16., 0.6, l)
                        })),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(
                    call_btn(
                        "mini-mute",
                        if call.muted { Icon::MicOff } else { Icon::Mic },
                        if call.muted { "Unmute" } else { "Mute" },
                        36.,
                        if call.muted { Fill::On } else { Fill::Off },
                        l,
                    )
                    .on_click(|_, _, cx| state::toggle_mute(cx)),
                )
                .children((system::CAMERA && !(seen.group && !call.video)).then(|| {
                    call_btn(
                        "mini-camera",
                        if seen.camera_on {
                            Icon::Video
                        } else {
                            Icon::VideoOff
                        },
                        if seen.camera_on {
                            "Turn camera off"
                        } else {
                            "Turn camera on"
                        },
                        36.,
                        if seen.camera_on { Fill::On } else { Fill::Off },
                        l,
                    )
                    .on_click(|_, _, cx| state::toggle_camera(cx))
                }))
                .child(div().flex_1())
                .child(
                    call_pill("mini-return", Some(Icon::Maximize), "Return to call", l)
                        .on_click(|_, _, cx| state::restore(cx)),
                )
                .child(
                    call_btn(
                        "mini-end",
                        Icon::PhoneOff,
                        "End call",
                        36.,
                        Fill::Decline,
                        l,
                    )
                    .on_click(|_, _, cx| state::hang_up(cx)),
                ),
        );
    div()
        .id("call-mini")
        .role(Role::Dialog)
        .aria_label("Call, minimised")
        .absolute()
        .right(px(20.))
        .bottom(px(20.))
        .occlude()
        .child(arrive(card, "call-mini-in", 8., seen.still))
        .into_any_element()
}

impl Render for Layer {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        // The keyboard goes to the call once its screen shows: a call answered from its card
        // asks for it while the card still shows, and gets it a draw later.
        let (surface, focus, wants_focus) = self.center.update(cx, |c, _| {
            let surface = c.surface();
            let takes = matches!(surface, Surface::Panel | Surface::Permission);
            let wants = takes && std::mem::take(&mut c.wants_focus);
            (surface, c.focus.clone(), wants)
        });
        let elsewhere = self.model.read(cx).elsewhere.clone();
        let still = !self.model.read(cx).settings.animations;
        let seen = self.center.update(cx, |c, cx| c.seen(window, cx));
        if wants_focus {
            window.focus(&focus, cx);
        }
        let content = match (surface, seen) {
            (Surface::Permission, _) => Some(explainer(&focus, l)),
            (Surface::Ringing, Some(seen)) => Some(ringing(&seen, l, cx)),
            (Surface::Mini, Some(seen)) => Some(mini(&seen, l, cx)),
            (Surface::Panel, Some(seen)) => Some(panel(&seen, &focus, l, cx)),
            (Surface::Nothing, _) => elsewhere.map(|live| {
                let who = self.center.update(cx, |c, cx| on_what(&live, c, cx));
                if live.asked {
                    asked(&live, &who, still, l, cx)
                } else {
                    bar(&live, &who, pane_top(window), still, l)
                }
            }),
            _ => None,
        };
        div().absolute().inset_0().children(content)
    }
}
