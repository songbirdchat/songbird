//! Making something to send from the attach menu: a poll, an event and a
//! contact card. Each is a sheet; Send closes it and the core sends.

use chrono::{Local, NaiveDate, NaiveTime, TimeZone as _, Timelike as _};
use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{
    App, AppContext as _, Context, Entity, Role, SharedString, Window, div, prelude::*, px,
};
use songbird_design_tokens as dt;
use songbird_session::{Found, MAX_OPTIONS, MAX_QUESTION_CHARS, SavedContact};

use crate::core::model::{attempt, model, run, send};
use crate::design::{
    INSET_AVATAR, INSET_PLAIN, avatar, button, empty_state, field, footnote, group, labelled_field,
    look, overlay, row, search_field, toast,
};

/// A field on a sheet: its state, made in `window`.
fn input(placeholder: &str, window: &mut Window, cx: &mut App) -> Entity<InputState> {
    let placeholder = placeholder.to_owned();
    cx.new(|cx| InputState::new(window, cx).placeholder(placeholder))
}

/// "Poll": a question, two to twelve options, one answer or several.
struct Poll {
    chat: songbird_session::SendTarget,
    question: Entity<InputState>,
    options: Vec<Entity<InputState>>,
    multiple: bool,
    quiz: bool,
    answer: Option<usize>,
}

/// Opens "Poll" for `chat`.
pub fn poll(chat: songbird_session::SendTarget, window: &mut Window, cx: &mut App) {
    let question = input("Ask something", window, cx);
    let options = (1..=4)
        .map(|i| input(&format!("Option {i}"), window, cx))
        .collect();
    let view = cx.new(|cx| {
        let this = Poll {
            chat,
            question: question.clone(),
            options,
            multiple: false,
            quiz: false,
            answer: None,
        };
        for state in std::iter::once(&this.question).chain(this.options.iter()) {
            cx.subscribe_in(
                state,
                window,
                |_: &mut Poll, _, event: &InputEvent, _, cx| {
                    if let InputEvent::Change = event {
                        cx.notify();
                    }
                },
            )
            .detach();
        }
        this
    });
    overlay::sheet("Poll or quiz", view.into(), window, cx);
    question.update(cx, |state, cx| state.focus(window, cx));
}

impl Poll {
    fn parts(&self, cx: &App) -> (String, Vec<String>) {
        let question = self.question.read(cx).value().trim().to_owned();
        let options = self
            .options
            .iter()
            .map(|o| o.read(cx).value().trim().to_owned())
            .filter(|o| !o.is_empty())
            .collect();
        (question, options)
    }

    fn correct(&self, cx: &App) -> Option<u32> {
        let answer = self.answer.filter(|_| self.quiz)?;
        let position = self
            .options
            .iter()
            .enumerate()
            .filter(|(_, field)| !field.read(cx).value().trim().is_empty())
            .position(|(i, _)| i == answer)?;
        u32::try_from(position).ok()
    }

    fn ready(&self, cx: &App) -> bool {
        let (question, options) = self.parts(cx);
        !question.is_empty()
            && question.chars().count() <= MAX_QUESTION_CHARS
            && question.len() <= 512
            && options.len() >= 2
            && (!self.quiz || self.correct(cx).is_some())
            && options.iter().all(|o| o.len() <= 256)
            && options
                .iter()
                .map(|o| o.to_lowercase())
                .collect::<std::collections::HashSet<_>>()
                .len()
                == options.len()
    }

    fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.ready(cx) {
            return;
        }
        let (question, options) = self.parts(cx);
        let (chat, multiple) = (self.chat, !self.quiz && self.multiple);
        let correct = self.correct(cx);
        overlay::close_sheet(window, cx);
        attempt(cx, "Couldn't send the poll", move |core| async move {
            core.send_poll(chat, question, options, multiple, correct)
                .await
        });
    }
}

impl Render for Poll {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let ready = self.ready(cx);
        let options = self
            .options
            .iter()
            .enumerate()
            .map(|(i, o)| {
                let control = field(o, format!("Option {}", i + 1), l);
                if !self.quiz {
                    return control.into_any_element();
                }
                let mark = button(
                    ("correct", i),
                    if self.answer == Some(i) {
                        "✓ Correct"
                    } else {
                        "Mark correct"
                    },
                )
                .small()
                .spoken(format!("Mark option {} correct", i + 1))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.answer = Some(i);
                    cx.notify();
                }));
                div()
                    .flex()
                    .gap_2()
                    .items_center()
                    .child(div().min_w_0().flex_1().child(control))
                    .child(if self.answer == Some(i) {
                        mark.primary()
                    } else {
                        mark.ghost()
                    })
                    .into_any_element()
            })
            .collect::<Vec<_>>();
        div()
            .px_4()
            .flex()
            .flex_col()
            .gap_3()
            .child(labelled_field(&self.question, "Question", None, None, l))
            .child(crate::design::section_title("Options", l).px_0().pt_2())
            .child(div().flex().flex_col().gap_2().children(options))
            .when(self.options.len() < MAX_OPTIONS, |el| {
                el.child(
                    div().child(
                        button("poll-add", "Add an option")
                            .ghost()
                            .small()
                            .on_click(cx.listener(|this, _, window, cx| {
                                let n = this.options.len() + 1;
                                let state = input(&format!("Option {n}"), window, cx);
                                cx.subscribe_in(
                                    &state,
                                    window,
                                    |_: &mut Poll, _, event: &InputEvent, _, cx| {
                                        if let InputEvent::Change = event {
                                            cx.notify();
                                        }
                                    },
                                )
                                .detach();
                                state.update(cx, |s, cx| s.focus(window, cx));
                                this.options.push(state);
                                cx.notify();
                            })),
                    ),
                )
            })
            .child(
                group(
                    [
                        row("poll-quiz", "Quiz")
                            .switch(self.quiz)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.quiz = !this.quiz;
                                this.multiple = false;
                                cx.notify();
                            }))
                            .into_any_element(),
                        row("poll-multiple", "Allow multiple answers")
                            .switch(self.multiple)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.multiple = !this.multiple;
                                this.quiz = false;
                                cx.notify();
                            }))
                            .into_any_element(),
                    ],
                    INSET_PLAIN,
                    l,
                )
                .mx_0(),
            )
            .child(
                footnote(
                    if self.quiz {
                        "Mark one correct answer. It appears after voting or at close."
                    } else {
                        "Add a question and at least two different options."
                    },
                    l,
                )
                .mx_0(),
            )
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap_2()
                    .child(button("poll-cancel", "Cancel").on_click(|_, window, cx| {
                        overlay::close_sheet(window, cx);
                    }))
                    .child(
                        button("poll-send", "Send")
                            .primary()
                            .disabled(!ready)
                            .on_click(cx.listener(|this, _, window, cx| this.send(window, cx))),
                    ),
            )
    }
}

/// "Event": a title, a day and a start (an end if wanted), a place and details.
struct Event {
    chat: songbird_session::SendTarget,
    title: Entity<InputState>,
    day: Entity<InputState>,
    starts: Entity<InputState>,
    ends: Entity<InputState>,
    place: Entity<InputState>,
    details: Entity<InputState>,
    problem: Option<SharedString>,
}

/// Opens "Event" for `chat`, starting at the next whole hour.
pub fn event(chat: songbird_session::SendTarget, window: &mut Window, cx: &mut App) {
    let next = Local::now() + chrono::Duration::hours(1);
    let next = next
        .with_minute(0)
        .and_then(|t| t.with_second(0))
        .unwrap_or(next);
    let title = input("What's happening", window, cx);
    let day = input("2026-12-31", window, cx);
    let starts = input("18:00", window, cx);
    let ends = input("Optional, like 20:00", window, cx);
    let place = input("Optional", window, cx);
    let details = input("What's it about? Optional", window, cx);
    day.update(cx, |s, cx| {
        s.set_value(next.format("%Y-%m-%d").to_string(), window, cx)
    });
    starts.update(cx, |s, cx| {
        s.set_value(next.format("%H:%M").to_string(), window, cx)
    });
    let view = cx.new(|cx| {
        cx.subscribe_in(
            &title,
            window,
            |_: &mut Event, _, event: &InputEvent, _, cx| {
                if let InputEvent::Change = event {
                    cx.notify();
                }
            },
        )
        .detach();
        Event {
            chat,
            title: title.clone(),
            day,
            starts,
            ends,
            place,
            details,
            problem: None,
        }
    });
    overlay::sheet("Event", view.into(), window, cx);
    title.update(cx, |state, cx| state.focus(window, cx));
}

/// A day ("2026-12-31", or "31.12.2026") and a clock ("18:00") in this computer's time zone, as
/// milliseconds since 1970.
fn moment(day: &str, clock: &str) -> Option<u64> {
    let day = NaiveDate::parse_from_str(day.trim(), "%Y-%m-%d")
        .or_else(|_| NaiveDate::parse_from_str(day.trim(), "%d.%m.%Y"))
        .or_else(|_| NaiveDate::parse_from_str(day.trim(), "%d/%m/%Y"))
        .ok()?;
    let clock = NaiveTime::parse_from_str(clock.trim(), "%H:%M").ok()?;
    let at = Local.from_local_datetime(&day.and_time(clock)).earliest()?;
    u64::try_from(at.timestamp_millis()).ok()
}

impl Event {
    fn send(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let value = |s: &Entity<InputState>, cx: &App| s.read(cx).value().trim().to_owned();
        let title = value(&self.title, cx);
        if title.is_empty() {
            return;
        }
        let day = value(&self.day, cx);
        let Some(start_ms) = moment(&day, &value(&self.starts, cx)) else {
            self.problem = Some("Write the day like 2026-12-31 and the time like 18:00.".into());
            cx.notify();
            return;
        };
        let ends = value(&self.ends, cx);
        let end_ms = if ends.is_empty() {
            0
        } else {
            match moment(&day, &ends) {
                Some(end) if end > start_ms => end,
                _ => {
                    self.problem =
                        Some("The end must be a time after the start, like 20:00.".into());
                    cx.notify();
                    return;
                }
            }
        };
        let (chat, description, place) =
            (self.chat, value(&self.details, cx), value(&self.place, cx));
        overlay::close_sheet(window, cx);
        attempt(cx, "Couldn't send the event", move |core| async move {
            core.send_event(chat, title, description, start_ms, end_ms, place)
                .await
        });
    }
}

impl Render for Event {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let ready = !self.title.read(cx).value().trim().is_empty();
        div()
            .px_4()
            .flex()
            .flex_col()
            .gap_3()
            .child(labelled_field(&self.title, "Title", None, None, l))
            .child(
                div()
                    .flex()
                    .gap_2()
                    .child(labelled_field(&self.day, "Day", None, None, l).flex_1())
                    .child(labelled_field(&self.starts, "Starts", None, None, l).w(px(96.)))
                    .child(labelled_field(&self.ends, "Ends", None, None, l).w(px(140.))),
            )
            .child(labelled_field(&self.place, "Place", None, None, l))
            .child(labelled_field(&self.details, "Details", None, None, l))
            .children(
                self.problem.clone().map(|problem| {
                    crate::design::said(problem, dt::font::SMALL, 18., l.p.destructive)
                }),
            )
            .child(
                footnote(
                    "Everyone in the chat can answer Going, Maybe or Not going.",
                    l,
                )
                .mx_0(),
            )
            .child(
                div()
                    .flex()
                    .justify_end()
                    .gap_2()
                    .child(button("event-cancel", "Cancel").on_click(|_, window, cx| {
                        overlay::close_sheet(window, cx);
                    }))
                    .child(
                        button("event-send", "Send")
                            .primary()
                            .disabled(!ready)
                            .on_click(cx.listener(|this, _, window, cx| this.send(window, cx))),
                    ),
            )
    }
}

/// "Contact": someone from the saved contacts, not one who is blocked.
struct Contact {
    chat: songbird_session::SendTarget,
    query: Entity<InputState>,
    /// The usernames of blocked accounts, lower case: never offered.
    blocked: Vec<String>,
}

/// Opens "Contact" for `chat`.
pub fn contact(chat: songbird_session::SendTarget, window: &mut Window, cx: &mut App) {
    let query = input("Search contacts", window, cx);
    let view = cx.new(|cx| {
        cx.subscribe_in(
            &query,
            window,
            |_: &mut Contact, _, event: &InputEvent, _, cx| {
                if let InputEvent::Change = event {
                    cx.notify();
                }
            },
        )
        .detach();
        run(
            cx,
            |core| async move {
                let mut names = Vec::new();
                for account in core.blocked().await.unwrap_or_default() {
                    if let Ok(known) = core.known(account).await
                        && !known.username.is_empty()
                    {
                        names.push(known.username.to_lowercase());
                    }
                }
                names
            },
            |this: &mut Contact, names, cx| {
                this.blocked = names;
                cx.notify();
            },
        );
        Contact {
            chat,
            query: query.clone(),
            blocked: Vec::new(),
        }
    });
    overlay::sheet("Contact", view.into(), window, cx);
    query.update(cx, |state, cx| state.focus(window, cx));
}

/// Sends `contact` to `chat` as a card, with their account when the username finds one.
fn share(chat: songbird_session::SendTarget, contact: SavedContact, cx: &mut App) {
    send(
        cx,
        move |core| async move {
            let account = if contact.username.is_empty() {
                None
            } else {
                match core.find(contact.username.clone()).await {
                    Ok(Found::Account { account, .. }) => Some(account),
                    _ => None,
                }
            };
            core.send_contact(chat, account, contact.name, contact.username)
                .await
        },
        |sent, cx| {
            if let Err(e) = sent {
                log::warn!("send contact: {e}");
                toast::show("Couldn't send the contact", cx);
            }
        },
    );
}

impl Render for Contact {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let query = self.query.read(cx).value().trim().to_lowercase();
        let contacts: Vec<SavedContact> = model(cx)
            .read(cx)
            .contacts
            .iter()
            .filter(|c| !self.blocked.contains(&c.username.to_lowercase()))
            .filter(|c| {
                query.is_empty()
                    || c.name.to_lowercase().contains(&query)
                    || c.username.to_lowercase().contains(&query)
            })
            .cloned()
            .collect();
        let count = contacts.len();
        let chat = self.chat;
        let rows: Vec<gpui_kit::AnyElement> = contacts
            .into_iter()
            .enumerate()
            .map(|(i, contact)| {
                let mut face_id = [0_u8; 16];
                for (j, b) in contact.username.bytes().enumerate() {
                    face_id[j % 16] ^= b;
                }
                let face = avatar(face_id, &contact.name, 36., l, cx);
                let subtitle = if contact.username.is_empty() {
                    String::new()
                } else {
                    format!("@{}", contact.username)
                };
                let shared = contact.clone();
                row(("contact-pick", i), contact.name.clone())
                    .subtitle(subtitle)
                    .lead(face)
                    .on_click(move |_, window, cx| {
                        overlay::close_sheet(window, cx);
                        share(chat, shared.clone(), cx);
                    })
                    .into_any_element()
            })
            .collect();
        div()
            .px_4()
            .flex()
            .flex_col()
            .gap_3()
            .child(search_field(&self.query, "Search contacts", l))
            .child(if rows.is_empty() {
                empty_state(
                    crate::design::Icon::Contact,
                    "No contacts",
                    "People you save show here.",
                    None,
                    l,
                )
                .into_any_element()
            } else {
                div()
                    .id("contact-list")
                    .role(Role::List)
                    .aria_label("Contacts")
                    .aria_size_of_set(count)
                    .child(group(rows, INSET_AVATAR, l).mx_0())
                    .into_any_element()
            })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_day_and_a_clock_are_read() {
        let a = moment("2026-12-31", "18:00").unwrap();
        let b = moment("31.12.2026", "18:00").unwrap();
        assert_eq!(a, b);
        assert_eq!(moment("2026-12-31", "19:30").unwrap() - a, 90 * 60 * 1000);
        assert!(moment("tomorrow", "18:00").is_none());
        assert!(moment("2026-12-31", "6pm").is_none());
    }
}
