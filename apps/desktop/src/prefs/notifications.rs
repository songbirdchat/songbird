//! Notifications: what notifies for messages, groups and calls, the tones, sounds,
//! and the private preview. The core applies every switch when it decides a notice
//! (`notify.rs`: whether there is one, its words, its tone, whether it is silent); this page
//! only sets them. The tone pages play each sound as it is chosen.

use gpui_kit::{AnyView, App, Context, FontWeight, Subscription, Window, div, prelude::*, px};
use songbird_design_tokens as dt;
use songbird_session::{MESSAGE_TONES, RINGTONES};

use super::parts::{change, column, settings, simple, switch_row, value_row};
use super::sound;
use crate::core::model::{core, model, run};
use crate::design::overlay;
use crate::design::parts::Spoken as _;
use crate::design::{
    INSET_PLAIN, Icon, Look, footnote, group, icon_tile, look, row, section_title, text, toast,
};
use crate::shell::nav;
use crate::shell::page::page as frame;
use gpui_kit::PathPromptOptions;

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
                        value_row("notify-message-tone", "Message tone", None, tone_title(&s.message_tone), |_, cx| {
                            nav::push("message-tone", tone_page(ToneKind::Message, cx), cx);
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
                        value_row("notify-group-tone", "Notification tone", None,
                            if s.group_tone.is_empty() { "Default".to_string() } else { tone_title(&s.group_tone) }, |_, cx| {
                            nav::push("group-tone", tone_page(ToneKind::Group, cx), cx);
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
                        value_row("notify-ringtone", "Ringtone", None, tone_title(&s.ringtone), |_, cx| {
                            nav::push("ringtone", tone_page(ToneKind::Call, cx), cx);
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
#[derive(Clone, Copy)]
enum ToneKind {
    Call,
    Group,
    Message,
    Chat([u8; 16], bool),
}

impl ToneKind {
    fn ring(self) -> bool {
        matches!(self, Self::Call | Self::Chat(_, true))
    }
}

pub(crate) fn open_chat_sound(id: [u8; 16], ring: bool, cx: &mut App) {
    nav::push(
        if ring { "chat-ring" } else { "chat-tone" },
        tone_page(ToneKind::Chat(id, ring), cx),
        cx,
    );
}

pub(crate) fn tone_title(id: &str) -> String {
    if id.is_empty() {
        return "Default".into();
    }
    if songbird_session::sounds::valid_id(id, false) || songbird_session::sounds::valid_id(id, true)
    {
        let dir = crate::core::config::data_dir();
        return songbird_session::sounds::display_title(&dir, id).unwrap_or_else(|| {
            if id.starts_with("sbmsg-") {
                "Unavailable · Chirp".into()
            } else {
                "Unavailable · Songbird".into()
            }
        });
    }
    id.to_string()
}

struct TonePage {
    kind: ToneKind,
    personal: Vec<(String, String)>,
    busy: bool,
    _model: Subscription,
}

fn tone_page(kind: ToneKind, cx: &mut App) -> AnyView {
    cx.new(|cx| TonePage {
        kind,
        personal: core(cx).personal_sounds(kind.ring()),
        busy: false,
        _model: cx.observe(&model(cx), |_, _, cx| cx.notify()),
    })
    .into()
}

impl TonePage {
    fn choose(&mut self, tone: &str, cx: &mut Context<Self>) {
        let next = tone.to_owned();
        match self.kind {
            ToneKind::Chat(id, ring) => {
                let result = if ring {
                    core(cx).set_chat_ringtone(id, next)
                } else {
                    core(cx).set_chat_tone(id, next)
                };
                if let Err(e) = result {
                    toast::show(e.to_string(), cx);
                    return;
                }
            }
            ToneKind::Call => change(cx, move |s| s.ringtone = next),
            ToneKind::Message => change(cx, move |s| s.message_tone = next),
            ToneKind::Group => change(cx, move |s| s.group_tone = next),
        }
        if !sound::has(tone) {
            sound::stop();
        } else if !sound::play(tone) {
            toast::show("This computer has nothing to play the sound on.", cx);
        }
    }

    fn import(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Choose sound".into()),
        });
        cx.spawn(async move |this, cx| {
            let Some(path) = picked
                .await
                .ok()
                .and_then(Result::ok)
                .flatten()
                .and_then(|mut p| p.pop())
            else {
                return;
            };
            let _ = this.update(cx, |page, cx| {
                page.busy = true;
                cx.notify();
                let ring = page.kind.ring();
                run(
                    cx,
                    move |core| async move {
                        let title = path
                            .file_stem()
                            .unwrap_or_default()
                            .to_string_lossy()
                            .into_owned();
                        let bytes = tokio::task::spawn_blocking(move || {
                            use std::io::Read as _;
                            let mut buf = Vec::new();
                            if !std::fs::metadata(&path).ok()?.is_file() {
                                return None;
                            }
                            std::fs::File::open(path)
                                .ok()?
                                .take(12 * 1024 * 1024 + 1)
                                .read_to_end(&mut buf)
                                .ok()?;
                            Some(buf)
                        })
                        .await
                        .ok()
                        .flatten()
                        .ok_or(songbird_session::CoreError::Invalid(
                            "couldn’t open this sound",
                        ))?;
                        core.import_sound(ring, title, bytes).await
                    },
                    move |page, result, cx| {
                        page.busy = false;
                        match result {
                            Ok(id) => {
                                page.personal = core(cx).personal_sounds(ring);
                                page.choose(&id, cx);
                            }
                            Err(e) => toast::show(e.to_string(), cx),
                        }
                        cx.notify();
                    },
                );
            });
        })
        .detach();
    }

    fn remove(&mut self, id: &str, selected: bool, cx: &mut Context<Self>) {
        sound::stop();
        if let Err(e) = core(cx).remove_sound(id) {
            toast::show(e.to_string(), cx);
            return;
        }
        self.personal.retain(|(key, _)| key != id);
        if selected {
            self.choose(
                match self.kind {
                    ToneKind::Call => "Songbird",
                    ToneKind::Message => "Chirp",
                    _ => "",
                },
                cx,
            );
            sound::stop();
        }
        cx.notify();
    }
}

impl Drop for TonePage {
    fn drop(&mut self) {
        sound::stop();
    }
}

impl Render for TonePage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let s = settings(cx);
        let ring = self.kind.ring();
        let chosen = match self.kind {
            ToneKind::Chat(id, _) => model(cx)
                .read(cx)
                .chat(id)
                .map(|chat| {
                    if ring {
                        chat.state.ringtone.clone()
                    } else {
                        chat.state.tone.clone()
                    }
                })
                .unwrap_or_default(),
            ToneKind::Call => s.ringtone,
            ToneKind::Group => s.group_tone,
            ToneKind::Message => s.message_tone,
        };
        let (key, title, tones): (_, _, &[&str]) = if ring {
            ("ringtone", "Ringtone", &RINGTONES)
        } else {
            ("message-tone", "Notification tone", &MESSAGE_TONES)
        };
        let default = matches!(self.kind, ToneKind::Group | ToneKind::Chat(..));
        let built_in = default
            .then_some("")
            .into_iter()
            .chain(tones.iter().copied());
        let mut rows = Vec::new();
        for (i, (id, title)) in self.personal.iter().enumerate() {
            let selected = chosen == *id;
            let pick = id.clone();
            rows.push(
                row(("personal", i), title.clone())
                    .radio(selected)
                    .on_click(cx.listener(move |page, _, _, cx| page.choose(&pick, cx)))
                    .into_any_element(),
            );
            let delete = id.clone();
            rows.push(row(("remove-sound",i),format!("Remove {title}…")).on_click(cx.listener(move |_, _, window, cx| {
                let page = cx.entity();
                let delete = delete.clone();
                overlay::confirm("Remove this sound?", "Only the local copy will be removed. Other chats using it will play a built-in sound.", "Remove",window,cx,
                    move |_,cx| page.update(cx, |p,cx| p.remove(&delete,selected,cx)));
            })).into_any_element());
        }
        rows.push(
            row(
                "import",
                if self.busy {
                    "Importing…"
                } else {
                    "Import sound…"
                },
            )
            .on_click(cx.listener(|page, _, _, cx| page.import(cx)))
            .into_any_element(),
        );
        let note = if ring {
            "The first 25 seconds stay on this computer."
        } else if cfg!(target_os = "macos") {
            "The first 5 seconds are saved in ~/Library/Sounds for system alerts."
        } else {
            "The first 5 seconds stay on this computer."
        };
        let body = column()
            .child(section_title("Built in", l))
            .child(group(
                built_in.enumerate().map(|(i, tone)| {
                    row(("tone", i), tone_title(tone))
                        .radio(chosen == tone)
                        .on_click(cx.listener(move |this, _, _, cx| this.choose(tone, cx)))
                        .into_any_element()
                }),
                INSET_PLAIN,
                l,
            ))
            .child(section_title("On this computer", l))
            .child(group(rows, INSET_PLAIN, l))
            .child(footnote(
                format!("WAV, MP3 or M4A up to 12 MB. {note} Other devices use a built-in sound."),
                l,
            ));
        frame(key, title, Vec::new(), body, window, cx)
    }
}
