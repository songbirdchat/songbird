//! The cards a message can be: a poll to vote in, an event to answer, a shared
//! contact, and a place on its map.

use gpui_kit::{AnyElement, App, FontWeight, Role, SharedString, div, prelude::*, px};
use songbird_design_tokens as dt;
use songbird_session::{MessageBody, MessageItem, Rsvp, SavedContact};

use super::bubbles::pressable;
use super::map::{self, Geo};
use crate::core::model::{attempt, core, model};
use crate::design::parts::Spoken as _;
use crate::design::time::full;
use crate::design::{Icon, Look, avatar, c, icon, text, toast};
use crate::shell::nav::{self, hex};

/// A card's width (280-wide cards).
const CARD_W: f32 = 256.;

/// The card `message` is.
pub fn card(
    chat: [u8; 16],
    message: &MessageItem,
    ink: dt::Rgba,
    l: Look,
    cx: &mut App,
) -> AnyElement {
    match &message.body {
        MessageBody::Poll {
            question,
            options,
            mine,
            multiple,
            correct_option,
            closed,
        } => poll(
            chat,
            message,
            question,
            options,
            mine,
            *multiple,
            *correct_option,
            *closed,
            ink,
            l,
            cx,
        ),
        MessageBody::Event {
            title,
            description,
            start_ms,
            end_ms,
            place,
            going,
            maybe,
            declined,
            mine,
        } => event(
            chat,
            message,
            &Event {
                title,
                description,
                start_ms: *start_ms,
                end_ms: *end_ms,
                place,
                counts: (*going, *maybe, *declined),
                mine: *mine,
            },
            ink,
            l,
        ),
        MessageBody::Contact {
            name,
            account,
            username,
        } => contact(message, name, *account, username, ink, l, cx),
        MessageBody::Location {
            lat,
            lon,
            live: Some(live),
            ..
        } => super::live::bubble(
            chat,
            message,
            Geo {
                lat: *lat,
                lon: *lon,
            },
            live,
            ink,
            l,
            cx,
        ),
        MessageBody::Location {
            label,
            address,
            lat,
            lon,
            live: None,
        } => location(
            message,
            label,
            address,
            Geo {
                lat: *lat,
                lon: *lon,
            },
            ink,
            l,
            cx,
        ),
        _ => div().into_any_element(),
    }
}

/// A small line over a card saying what it is.
fn kicker(glyph: Icon, words: &str, ink: dt::Rgba) -> AnyElement {
    div()
        .flex()
        .items_center()
        .gap(px(6.))
        .child(icon(glyph, 14., ink.opacity(0.7)))
        .child(text(
            words.to_owned(),
            dt::font::CAPTION,
            16.,
            ink.opacity(0.7),
        ))
        .into_any_element()
}

/// The options chosen after a press on option `idx`: in a poll of one choice the press picks it
/// (or takes it back); in a poll of many it adds or removes it.
fn after_press(mine: &[u32], idx: u32, multiple: bool) -> Vec<u32> {
    let mut chosen: Vec<u32> = mine.to_vec();
    if multiple {
        if let Some(at) = chosen.iter().position(|v| *v == idx) {
            chosen.remove(at);
        } else {
            chosen.push(idx);
            chosen.sort_unstable();
        }
        chosen
    } else if chosen == [idx] {
        Vec::new()
    } else {
        vec![idx]
    }
}

/// A poll: its question, "Select one" or "Select one or more", the options with their
/// votes as bars once this account voted or the poll closed; a press votes, a second takes the
/// vote back. Its author can close it, and then it shows the final results.
#[allow(clippy::too_many_arguments, reason = "a poll's parts")]
fn poll(
    chat: [u8; 16],
    message: &MessageItem,
    question: &str,
    options: &[songbird_session::PollOption],
    mine: &[u32],
    multiple: bool,
    correct_option: Option<u32>,
    closed: bool,
    ink: dt::Rgba,
    l: Look,
    cx: &mut App,
) -> AnyElement {
    let quiz = correct_option.is_some();
    let title = if quiz { "Quiz" } else { "Poll" };
    let end = if quiz { "Close quiz" } else { "Close poll" };
    let total: u32 = options.iter().map(|o| o.votes).sum();
    let voted = !mine.is_empty();
    let shows_votes = voted || closed;
    let hexed = hex(&message.id);
    let (author, id) = (message.author, message.id);
    let kind = if closed {
        "Final results"
    } else if let Some(answer) = correct_option
        && voted
    {
        if mine.contains(&answer) {
            "Correct!"
        } else {
            "Try again"
        }
    } else if multiple {
        "Select one or more"
    } else {
        "Select one"
    };
    let count = options.len();
    let rows = options.iter().enumerate().map(|(i, option)| {
        #[allow(clippy::cast_possible_truncation, reason = "at most twelve options")]
        let idx = i as u32;
        let chosen = mine.contains(&idx);
        let votes = if option.votes == 1 {
            "1 vote".to_owned()
        } else {
            format!("{} votes", option.votes)
        };
        let mut spoken = option.text.clone();
        if shows_votes {
            spoken.push_str(&format!(", {votes}"));
        }
        let picked = mine.to_vec();
        #[allow(clippy::cast_precision_loss, reason = "a share for a bar")]
        let share = if total > 0 {
            option.votes as f32 / total as f32
        } else {
            0.
        };
        let correct = shows_votes && correct_option == Some(idx);
        let wrong = quiz && chosen && !correct;
        if correct {
            spoken.push_str(", correct answer");
        }
        if wrong {
            spoken.push_str(", incorrect");
        }
        let mark = if chosen || correct {
            div()
                .size(px(18.))
                .flex_none()
                .rounded(px(if multiple { 5. } else { 9. }))
                .bg(c(l.p.primary))
                .flex()
                .items_center()
                .justify_center()
                .child(icon(
                    if wrong { Icon::Close } else { Icon::Check },
                    12.,
                    l.p.primary_foreground,
                ))
        } else {
            div()
                .size(px(18.))
                .flex_none()
                .rounded(px(if multiple { 5. } else { 9. }))
                .border_2()
                .border_color(c(ink.opacity(0.45)))
        };
        let line = div()
            .flex()
            .items_center()
            .gap_2()
            .child(mark)
            .child(
                text(option.text.clone(), dt::font::SMALL, 18., ink)
                    .flex_1()
                    .min_w_0(),
            )
            .when(shows_votes, |el| {
                el.child(
                    text(
                        if multiple {
                            option.votes.to_string()
                        } else {
                            format!("{:.0}%", share * 100.)
                        },
                        dt::font::CAPTION,
                        16.,
                        ink.opacity(0.8),
                    )
                    .font_weight(FontWeight::SEMIBOLD),
                )
            });
        let portraits = (shows_votes && !option.voters.is_empty()).then(|| {
            let faces = option
                .voters
                .iter()
                .enumerate()
                .map(|(i, id)| {
                    let name = {
                        let m = model(cx).read(cx);
                        if m.me() == Some(*id) {
                            m.profile.name.clone()
                        } else {
                            m.chat(*id)
                                .map_or_else(|| "?".into(), |chat| chat.title.clone())
                        }
                    };
                    avatar(*id, &name, 18., l, cx).ml(px(if i == 0 { 0. } else { -4. }))
                })
                .collect::<Vec<_>>();
            let extra = option
                .votes
                .saturating_sub(u32::try_from(faces.len()).unwrap_or_default());
            div()
                .flex()
                .items_center()
                .children(faces)
                .when(extra > 0, |el| {
                    el.child(text(format!("+{extra}"), 11., 16., ink).ml_1())
                })
        });
        let bar = shows_votes.then(|| {
            div()
                .h(px(5.))
                .w_full()
                .rounded_full()
                .bg(c(ink.opacity(0.1)))
                .child(
                    div()
                        .h_full()
                        .w(gpui_kit::relative(share))
                        .rounded_full()
                        .bg(c(l.p.primary)),
                )
        });
        let role = if multiple {
            Role::CheckBox
        } else {
            Role::RadioButton
        };
        let mut row = div()
            .id(SharedString::from(format!("poll-{hexed}-{i}")))
            .role(role)
            .aria_label(SharedString::from(spoken))
            .aria_toggled(crate::design::toggled(chosen))
            .aria_position_in_set(i + 1)
            .aria_size_of_set(count)
            .flex()
            .flex_col()
            .gap_1()
            .py_2()
            .px_2()
            .rounded(px(12.))
            .bg(c(ink.opacity(if correct || (chosen && !quiz) {
                0.13
            } else {
                0.055
            })))
            .child(line)
            .children(portraits)
            .children(bar);
        if !closed {
            row = row
                .focusable()
                .tab_stop(true)
                .cursor_pointer()
                .hover(move |s| s.bg(c(ink.opacity(0.06))))
                .focus_visible(move |s| s.shadow(crate::design::ring(l)))
                .on_click(move |_, _, cx| {
                    let options = after_press(&picked, idx, multiple);
                    attempt(cx, "Couldn't vote", move |core| async move {
                        core.vote(chat, author, id, options).await
                    });
                });
        }
        row.into_any_element()
    });
    let summary = match total {
        0 => "No votes yet".to_owned(),
        1 => "1 vote".to_owned(),
        n => format!("{n} votes"),
    };
    let close = (message.mine && !closed).then(|| {
        pressable(format!("poll-close-{hexed}"), Role::Button, end, l)
            .px_1()
            .rounded(px(6.))
            .on_click(move |_, window, cx| {
                crate::design::overlay::ask_first(
                    if quiz {
                        "Close this quiz?"
                    } else {
                        "Close this poll?"
                    },
                    "No one can vote after this, and the results become final.",
                    end,
                    window,
                    cx,
                    move |_, cx| {
                        attempt(cx, "Couldn't close the poll", move |core| async move {
                            core.close_poll(chat, id).await
                        });
                    },
                );
            })
            .child(text(end, dt::font::SMALL, 18., l.p.primary).font_weight(FontWeight::SEMIBOLD))
    });
    div()
        .w(px(CARD_W))
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(kicker(
            if quiz { Icon::HelpCircle } else { Icon::Poll },
            &format!("{title}  ·  {kind}"),
            ink,
        ))
        .child(
            div()
                .id(SharedString::from(format!("poll-question-{hexed}")))
                .role(Role::Heading)
                .aria_level(3)
                .aria_label(SharedString::from(format!("{title}: {question}. {kind}")))
                .child(
                    text(question.to_owned(), dt::font::BODY_DESKTOP, 20., ink)
                        .font_weight(FontWeight::SEMIBOLD),
                ),
        )
        .child(
            div()
                .id(SharedString::from(format!("poll-options-{hexed}")))
                .role(if multiple {
                    Role::Group
                } else {
                    Role::RadioGroup
                })
                .aria_label(SharedString::from(question.to_owned()))
                .flex()
                .flex_col()
                .gap_1()
                .children(rows),
        )
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .child(text(summary, dt::font::CAPTION, 16., ink.opacity(0.7)))
                .children(close),
        )
        .into_any_element()
}

/// An event's facts.
struct Event<'a> {
    title: &'a str,
    description: &'a str,
    start_ms: u64,
    end_ms: u64,
    place: &'a str,
    counts: (u32, u32, u32),
    mine: Option<Rsvp>,
}

/// When an event is, in words.
fn when(start_ms: u64, end_ms: u64) -> String {
    if start_ms == 0 {
        return "No time set".to_owned();
    }
    let start = full(start_ms);
    if end_ms > start_ms {
        format!("{start} – {}", crate::design::time::clock(end_ms))
    } else {
        start
    }
}

/// An event: its title, when, where and what it is about, how many go, and
/// Going, Maybe and Not going (each person's last answer counts).
fn event(
    chat: [u8; 16],
    message: &MessageItem,
    e: &Event<'_>,
    ink: dt::Rgba,
    l: Look,
) -> AnyElement {
    let hexed = hex(&message.id);
    let (author, id) = (message.author, message.id);
    let (going, maybe, declined) = e.counts;
    let answers = [
        (Rsvp::Going, "Going"),
        (Rsvp::Maybe, "Maybe"),
        (Rsvp::Declined, "Not going"),
    ];
    let buttons = answers.into_iter().enumerate().map(|(i, (answer, label))| {
        let chosen = e.mine == Some(answer);
        div()
            .id(SharedString::from(format!("event-{hexed}-{i}")))
            .role(Role::RadioButton)
            .aria_label(label)
            .aria_toggled(crate::design::toggled(chosen))
            .aria_position_in_set(i + 1)
            .aria_size_of_set(3)
            .focusable()
            .tab_stop(true)
            .cursor_pointer()
            .focus_visible(move |s| s.shadow(crate::design::ring(l)))
            .h(px(28.))
            .px(px(10.))
            .flex()
            .items_center()
            .rounded_full()
            .bg(c(if chosen {
                l.p.primary
            } else {
                ink.opacity(0.1)
            }))
            .on_click(move |_, _, cx| {
                attempt(cx, "Couldn't answer the event", move |core| async move {
                    core.rsvp(chat, author, id, answer).await
                });
            })
            .child(
                text(
                    label,
                    dt::font::CAPTION,
                    16.,
                    if chosen { l.p.primary_foreground } else { ink },
                )
                .font_weight(FontWeight::SEMIBOLD),
            )
            .into_any_element()
    });
    let when = when(e.start_ms, e.end_ms);
    div()
        .w(px(CARD_W))
        .flex()
        .flex_col()
        .gap(px(6.))
        .child(kicker(Icon::Calendar, "Event", ink))
        .child(
            div()
                .id(SharedString::from(format!("event-title-{hexed}")))
                .role(Role::Heading)
                .aria_level(3)
                .aria_label(SharedString::from(format!("Event: {}", e.title)))
                .child(
                    text(e.title.to_owned(), dt::font::BODY_DESKTOP, 20., ink)
                        .font_weight(FontWeight::SEMIBOLD),
                ),
        )
        .child(crate::design::said(when, dt::font::SMALL, 18., ink))
        .when(!e.place.is_empty(), |el| {
            el.child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(icon(Icon::MapPin, 13., ink.opacity(0.8)))
                    .child(crate::design::said(
                        e.place.to_owned(),
                        dt::font::SMALL,
                        18.,
                        ink.opacity(0.8),
                    )),
            )
        })
        .when(!e.description.is_empty(), |el| {
            el.child(crate::design::said(
                e.description.to_owned(),
                dt::font::SMALL,
                18.,
                ink.opacity(0.8),
            ))
        })
        .child(crate::design::said(
            format!("{going} going · {maybe} maybe · {declined} not going"),
            dt::font::CAPTION,
            16.,
            ink.opacity(0.7),
        ))
        .child(
            div()
                .id(SharedString::from(format!("event-answers-{hexed}")))
                .role(Role::RadioGroup)
                .aria_label("Your answer")
                .flex()
                .gap(px(6.))
                .children(buttons),
        )
        .into_any_element()
}

/// A shared contact: their avatar, name and @handle; Message (or "They're not on
/// Songbird yet"), and Save to contacts or "Saved".
fn contact(
    message: &MessageItem,
    name: &str,
    account: Option<[u8; 16]>,
    username: &str,
    ink: dt::Rgba,
    l: Look,
    cx: &mut App,
) -> AnyElement {
    let hexed = hex(&message.id);
    let saved = !username.is_empty()
        && model(cx)
            .read(cx)
            .contacts
            .iter()
            .any(|c| c.username == username);
    let face = account.unwrap_or_else(|| {
        let mut id = [0_u8; 16];
        for (i, b) in username.bytes().enumerate() {
            id[i % 16] ^= b;
        }
        id
    });
    let shown = if name.is_empty() {
        format!("@{username}")
    } else {
        name.to_owned()
    };
    let message_button = pressable(
        format!("contact-message-{hexed}"),
        Role::Button,
        format!("Message {shown}"),
        l,
    )
    .h(px(28.))
    .px(px(12.))
    .flex()
    .items_center()
    .rounded_full()
    .bg(c(ink.opacity(0.12)))
    .on_click(move |_, _, cx| match account {
        Some(account) => nav::open_chat(account, cx),
        None => toast::show("They're not on Songbird yet", cx),
    })
    .child(text("Message", dt::font::CAPTION, 16., ink).font_weight(FontWeight::SEMIBOLD));
    let (keep_name, keep_user) = (name.to_owned(), username.to_owned());
    let save: AnyElement = if username.is_empty() {
        div().into_any_element()
    } else if saved {
        div()
            .id(SharedString::from(format!("contact-saved-{hexed}")))
            .spoken(SharedString::from(format!("{shown} is in your contacts")))
            .child(text("Saved", dt::font::CAPTION, 16., ink.opacity(0.7)))
            .into_any_element()
    } else {
        pressable(
            format!("contact-save-{hexed}"),
            Role::Button,
            format!("Save {shown} to contacts"),
            l,
        )
        .h(px(28.))
        .px(px(12.))
        .flex()
        .items_center()
        .rounded_full()
        .on_click(move |_, _, cx| {
            let contact = SavedContact {
                name: keep_name.clone(),
                username: keep_user.clone(),
                ..SavedContact::default()
            };
            match core(cx).save_contact(contact) {
                Ok(_) => toast::show("Saved", cx),
                Err(e) => {
                    log::warn!("save contact: {e}");
                    toast::show("Couldn't save the contact", cx);
                }
            }
        })
        .child(
            text("Save to contacts", dt::font::CAPTION, 16., l.p.primary)
                .font_weight(FontWeight::SEMIBOLD),
        )
        .into_any_element()
    };
    div()
        .w(px(CARD_W))
        .flex()
        .flex_col()
        .gap(px(10.))
        .child(
            div()
                .id(SharedString::from(format!("contact-{hexed}")))
                .role(Role::Group)
                .aria_label(SharedString::from(if username.is_empty() {
                    format!("Contact: {shown}")
                } else {
                    format!("Contact: {shown}, @{username}")
                }))
                .flex()
                .items_center()
                .gap(px(10.))
                .child(avatar(face, &shown, 40., l, cx))
                .child(
                    div()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(
                            text(shown.clone(), dt::font::BODY_DESKTOP, 20., ink)
                                .font_weight(FontWeight::SEMIBOLD)
                                .truncate(),
                        )
                        .when(!username.is_empty(), |el| {
                            el.child(
                                text(
                                    format!("@{username}"),
                                    dt::font::SMALL,
                                    18.,
                                    ink.opacity(0.7),
                                )
                                .truncate(),
                            )
                        }),
                ),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap_2()
                .child(message_button)
                .child(save),
        )
        .into_any_element()
}

/// A place: a still map of it at zoom 15 from Songbird's own map server, its
/// pin at the centre, then its name; a press opens the map to move around it.
fn location(
    message: &MessageItem,
    label: &str,
    address: &str,
    place: Geo,
    ink: dt::Rgba,
    l: Look,
    cx: &mut App,
) -> AnyElement {
    let hexed = hex(&message.id);
    let coordinates = format!("{:.5}, {:.5}", place.lat, place.lon);
    let name = if label.is_empty() {
        "Location".to_owned()
    } else {
        label.to_owned()
    };
    // The sender's avatar marks the place, as on the live map.
    let (who, _) = super::live::who(message.author, cx);
    let picture = map::map(place, 15., CARD_W, 140., None, false, l, cx).child(
        super::live::avatar_pin(message.author, &who, (CARD_W / 2., 70.), None, false, l, cx),
    );
    let open_label = label.to_owned();
    let author = message.author;
    div()
        .w(px(CARD_W))
        .flex()
        .flex_col()
        .gap(px(8.))
        .child(
            pressable(
                format!("place-{hexed}"),
                Role::Button,
                format!("Map of {name}, opens it"),
                l,
            )
            .rounded(px(12.))
            .overflow_hidden()
            .on_click(move |_, window, cx| {
                map::open_place(&open_label, place, Some(author), window, cx);
            })
            .child(picture),
        )
        .child(
            div()
                .px(px(6.))
                .pb(px(2.))
                .flex()
                .flex_col()
                .gap(px(2.))
                .child(
                    crate::design::said(name.clone(), dt::font::SMALL, 18., ink)
                        .font_weight(FontWeight::MEDIUM),
                )
                // The street and town the sender gave, else the coordinates under a name.
                .when(!address.is_empty(), |el| {
                    el.child(text(
                        address.to_owned(),
                        dt::font::CAPTION,
                        16.,
                        ink.opacity(0.7),
                    ))
                })
                .when(address.is_empty() && label != coordinates, |el| {
                    el.child(text(coordinates, dt::font::CAPTION, 16., ink.opacity(0.7)))
                }),
        )
        .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_press_votes_and_a_second_takes_it_back() {
        assert_eq!(after_press(&[], 1, false), vec![1]);
        assert_eq!(after_press(&[1], 1, false), Vec::<u32>::new());
        assert_eq!(after_press(&[1], 2, false), vec![2]);
        assert_eq!(after_press(&[2], 0, true), vec![0, 2]);
        assert_eq!(after_press(&[0, 2], 2, true), vec![0]);
    }
}
