//! Notifications (SET-14): what notifies for messages, groups and calls, the tones, sounds,
//! and the private preview. The core applies every switch when it decides a notice
//! (`notify.rs`: whether there is one, its words, its tone, whether it is silent); this page
//! only sets them. The tone pages play each sound as it is chosen.

use gpui_kit::{AnyView, App, Context, FontWeight, Subscription, Window, div, prelude::*, px};
use songbird_design_tokens as dt;
use songbird_session::{MESSAGE_TONES, RINGTONES};

use super::parts::{change, column, settings, simple, switch_row, value_row};
use super::sound;
use crate::core::model::model;
use crate::design::parts::Spoken as _;
use crate::design::{
    INSET_PLAIN, Icon, Look, footnote, group, icon_tile, look, row, section_title, text, toast,
};
use crate::shell::nav;
use crate::shell::page::page as frame;

pub(super) fn page(cx: &mut App) -> AnyView {
    simple(
        "notifications",
        "Notifications",
        |l, _, cx| {
            let s = settings(cx);
            column()
                .child(section_title("Messages", l))
                .child(group(
                    [
                        switch_row("notify-messages", "Show notifications", "", None, s.notify_messages, |s, on| {
                            s.notify_messages = on;
                        }),
                        switch_row(
                            "notify-messages-reactions",
                            "Reaction notifications",
                            "Tell me when someone reacts to my messages.",
                            None,
                            s.reactions_messages,
                            |s, on| s.reactions_messages = on,
                        ),
                        value_row("notify-message-tone", "Message tone", None, s.message_tone.clone(), |_, cx| {
                            nav::push("message-tone", tone_page(false, cx), cx);
                        }),
                    ],
                    INSET_PLAIN,
                    l,
                ))
                .child(section_title("Groups", l))
                .child(group(
                    [
                        switch_row("notify-groups", "Show notifications", "", None, s.notify_groups, |s, on| {
                            s.notify_groups = on;
                        }),
                        switch_row(
                            "notify-groups-reactions",
                            "Reaction notifications",
                            "Tell me when someone reacts to my messages in groups.",
                            None,
                            s.reactions_groups,
                            |s, on| s.reactions_groups = on,
                        ),
                    ],
                    INSET_PLAIN,
                    l,
                ))
                .child(section_title("Calls", l))
                .child(group(
                    [
                        switch_row("notify-calls", "Show notifications", "", None, s.notify_calls, |s, on| {
                            s.notify_calls = on;
                        }),
                        value_row("notify-ringtone", "Ringtone", None, s.ringtone.clone(), |_, cx| {
                            nav::push("ringtone", tone_page(true, cx), cx);
                        }),
                    ],
                    INSET_PLAIN,
                    l,
                ))
                .child(section_title("Sound and privacy", l))
                .child(group(
                    [
                        switch_row(
                            "notify-sound",
                            "Play sounds",
                            "Sounds for incoming messages and calls while Songbird is open.",
                            None,
                            s.notify_sound,
                            |s, on| s.notify_sound = on,
                        ),
                        switch_row(
                            "notify-hide",
                            "Hide sender and message",
                            "Notifications only say \u{201C}New message\u{201D}. Open Songbird to see who wrote and what.",
                            None,
                            s.hide_notification_content,
                            |s, on| s.hide_notification_content = on,
                        ),
                    ],
                    INSET_PLAIN,
                    l,
                ))
                .child(section_title("Good to know", l))
                .child(
                    div()
                        .px_4()
                        .flex()
                        .flex_col()
                        .gap_3()
                        .child(note(
                            Icon::BellOff,
                            "Muting a chat",
                            "Mute any chat for 8 hours, 1 week or always from its info. Muted chats still count messages, quietly, and mentions of you still notify.",
                            l,
                        ))
                        .child(note(
                            Icon::Sliders,
                            "Per-chat settings",
                            "A chat's own sound or notification setting, set in its info, comes before these.",
                            l,
                        ))
                        .child(note(
                            Icon::Lock,
                            "What Apple and Google see",
                            "Only that something arrived for your device. The message is opened on your device.",
                            l,
                        )),
                )
        },
        cx,
    )
}

/// A thing to know: a glyph, a title and a sentence, read as one.
fn note(glyph: Icon, title: &'static str, line: &'static str, l: Look) -> impl IntoElement {
    div()
        .id(title)
        .spoken(format!("{title}. {line}"))
        .flex()
        .items_start()
        .gap_3()
        .child(icon_tile(glyph, l))
        .child(
            div()
                .flex_1()
                .min_w_0()
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(
                    text(title, dt::font::BODY_DESKTOP, 20., l.p.foreground)
                        .font_weight(FontWeight::MEDIUM),
                )
                .child(text(line, dt::font::SMALL, 18., l.p.muted_foreground)),
        )
}

/// The ringtone or the message tone: each choice plays as it is chosen.
struct TonePage {
    ring: bool,
    _model: Subscription,
}

fn tone_page(ring: bool, cx: &mut App) -> AnyView {
    cx.new(|cx| TonePage {
        ring,
        _model: cx.observe(&model(cx), |_, _, cx| cx.notify()),
    })
    .into()
}

impl TonePage {
    fn choose(&mut self, tone: &'static str, cx: &mut Context<Self>) {
        let ring = self.ring;
        change(cx, move |s| {
            if ring {
                s.ringtone = tone.to_owned();
            } else {
                s.message_tone = tone.to_owned();
            }
        });
        if !sound::has(tone) {
            sound::stop();
        } else if !sound::play(tone) {
            toast::show("This computer has nothing to play the sound on.", cx);
        }
    }
}

impl Drop for TonePage {
    fn drop(&mut self) {
        // Leaving the page ends the preview.
        sound::stop();
    }
}

impl Render for TonePage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let s = settings(cx);
        let (key, title, heading, tones, chosen): (_, _, _, &[&'static str], _) = if self.ring {
            (
                "ringtone",
                "Ringtone",
                "Songbird ringtones",
                &RINGTONES,
                s.ringtone,
            )
        } else {
            (
                "message-tone",
                "Message tone",
                "Message tones",
                &MESSAGE_TONES,
                s.message_tone,
            )
        };
        let body = column()
            .child(section_title(heading, l))
            .child(group(
                tones.iter().enumerate().map(|(i, tone)| {
                    let tone = *tone;
                    row(("tone", i), tone)
                        .radio(chosen == tone)
                        .on_click(cx.listener(move |this, _, _, cx| this.choose(tone, cx)))
                        .into_any_element()
                }),
                INSET_PLAIN,
                l,
            ))
            .child(footnote(
                "Songbird's own sounds. A chat can have its own, set in its info.",
                l,
            ));
        frame(key, title, Vec::new(), body, window, cx)
    }
}
