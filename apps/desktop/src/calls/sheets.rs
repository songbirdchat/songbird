//! The sheets over the call (NSH's `surface.rs`): "Audio and video" (CL-12), "Share your
//! screen" (CL-13), "More" (CL-11), "Verify this call" (CL-9) and "In this call" (CL-10).
//! Each is a dark panel on the stage; Escape or a press beside it closes it.

use gpui_kit::{
    AnyElement, App, Div, FontWeight, Role, SharedString, Stateful, div, prelude::*, px,
};
use songbird_calls_media::PlatformAudio;
use songbird_design_tokens as dt;

use super::parts::{
    call_icon_btn, call_pill, on_call, pressable, sheet_group, sheet_note, sheet_row,
    sheet_section, symbol,
};
use super::screen::Seen;
use super::state::{self, Sheet};
use super::system;
use crate::core::model::media;
use crate::design::parts::Spoken as _;
use crate::design::{Icon, Look, avatar, c, icon, key_label, shadow, text, wash};

/// One device in a list, and whether it is the one in use.
fn device_row(
    list: &'static str,
    index: usize,
    count: usize,
    name: &str,
    chosen: bool,
    l: Look,
) -> Stateful<Div> {
    let check = chosen.then(|| icon(Icon::Check, 18., l.p.call_foreground).into_any_element());
    pressable(
        sheet_row(
            (list, index),
            Role::ListBoxOption,
            None,
            name.to_owned(),
            None,
            check,
            l,
        )
        .aria_selected(chosen)
        .aria_position_in_set(index + 1)
        .aria_size_of_set(count),
        l,
    )
}

/// A list of devices: one choice among them.
fn device_list(label: &'static str, rows: Vec<AnyElement>, l: Look) -> Stateful<Div> {
    sheet_group(rows, l)
        .id(label)
        .role(Role::ListBox)
        .aria_label(label)
}

/// The microphone's level: five bars, lit as far as the level reaches; grey while muted.
fn meter(level: u8, muted: bool, l: Look) -> Stateful<Div> {
    let lit = if muted {
        0
    } else {
        usize::from(level.min(100)).div_ceil(20)
    };
    let spoken: SharedString = if muted {
        "Microphone muted".into()
    } else {
        format!("Microphone level {lit} of 5").into()
    };
    div()
        .id("mic-level")
        .spoken(spoken)
        .flex()
        .items_end()
        .gap(px(3.))
        .children((0..5).map(|i| {
            div().w(px(4.)).h(px(16.)).rounded(px(2.)).bg(if i < lit {
                c(l.p.primary)
            } else {
                wash(l.p.muted_foreground, 0.4)
            })
        }))
}

/// "Audio and video": the microphone with its level, the camera, the speakers.
fn devices(seen: &Seen, l: Look, cx: &mut App) -> Div {
    let (mic, camera, speaker) = &seen.chosen;
    let audio = media(cx).with_audio_devices(|audio: &PlatformAudio| {
        let mics: Vec<(String, String)> = audio
            .recording_devices()
            .map(|d| (d.id.as_str().to_owned(), d.name))
            .collect();
        let speakers: Vec<(String, String)> = audio
            .playout_devices()
            .map(|d| (d.id.as_str().to_owned(), d.name))
            .collect();
        (mics, speakers)
    });
    let mut body = div().flex().flex_col().child(
        div()
            .flex()
            .items_end()
            .child(sheet_section("Microphone", l).flex_1())
            .child(
                div()
                    .pr_5()
                    .pb_2()
                    .child(meter(seen.level, seen.call.muted, l)),
            ),
    );
    let audio_list = |list: &'static str,
                      all: &[(String, String)],
                      chosen: &Option<String>,
                      choose: fn(String, &mut App),
                      l: Look| {
        let count = all.len();
        let rows = all
            .iter()
            .enumerate()
            .map(|(i, (id, name))| {
                // Nothing chosen here yet: the first is the system's own choice.
                let on = chosen.as_ref().map_or(i == 0, |c| c == id);
                let id = id.clone();
                device_row(list, i, count, name, on, l)
                    .on_click(move |_, _, cx| choose(id.clone(), cx))
                    .into_any_element()
            })
            .collect();
        device_list(list, rows, l)
    };
    match &audio {
        Some((mics, _)) if !mics.is_empty() => {
            body = body.child(audio_list("Microphone", mics, mic, state::choose_mic, l));
        }
        _ => body = body.child(sheet_note("Devices appear once the call's audio is on.", l).pt_0()),
    }
    if system::CAMERA {
        body = body.child(sheet_section("Camera", l));
        let cameras = system::cameras();
        if cameras.is_empty() {
            body = body.child(sheet_note("No camera found.", l).pt_0());
        } else {
            let count = cameras.len();
            let rows = cameras
                .iter()
                .enumerate()
                .map(|(i, cam)| {
                    let on = camera.as_ref().map_or(i == 0, |c| *c == cam.id);
                    let id = cam.id.clone();
                    device_row("Camera", i, count, &cam.name, on, l)
                        .on_click(move |_, _, cx| state::choose_camera(id.clone(), cx))
                        .into_any_element()
                })
                .collect();
            body = body.child(device_list("Camera", rows, l));
        }
    }
    body = body.child(sheet_section("Speakers", l));
    match &audio {
        Some((_, speakers)) if !speakers.is_empty() => {
            body = body.child(audio_list(
                "Speakers",
                speakers,
                speaker,
                state::choose_speaker,
                l,
            ));
        }
        _ => body = body.child(sheet_note("Devices appear once the call's audio is on.", l).pt_0()),
    }
    body.child(sheet_note(
        "Devices are read from your computer. Songbird uses them only during calls.",
        l,
    ))
}

/// "Share your screen": the whole screen, or one window. The system's own picker asks which
/// on macOS.
fn share(l: Look) -> Div {
    let row = |id: &'static str,
               glyph: Icon,
               title: &'static str,
               subtitle: &'static str,
               window: bool| {
        pressable(
            sheet_row(
                id,
                Role::Button,
                Some(icon(glyph, 20., l.p.call_foreground).into_any_element()),
                title,
                Some(subtitle.into()),
                None,
                l,
            ),
            l,
        )
        .on_click(move |_, _, cx| state::share(window, cx))
        .into_any_element()
    };
    div()
        .flex()
        .flex_col()
        .pt_2()
        .child(sheet_group(
            {
                let mut rows = vec![row(
                    "share-screen",
                    Icon::Laptop,
                    "Entire screen",
                    "Everything on your display, including notifications",
                    false,
                )];
                // Only macOS asks the person which window (its own picker); elsewhere the
                // capturer would take whichever window the system lists first (PHX-M6, D-0308).
                if cfg!(target_os = "macos") {
                    rows.push(row("share-window", Icon::Layers, "Window", "One app's window", true));
                }
                rows
            },
            l,
        ))
        .child(sheet_note(
            "People in the call will see what you share. It's end-to-end encrypted, like the rest of the call.",
            l,
        ))
}

/// "More": what the controls have no room for, and the call's keys.
fn more(seen: &Seen, l: Look) -> Div {
    let row = |id: &'static str, glyph: Icon, title: &'static str, run: fn(&mut App)| {
        pressable(
            sheet_row(
                id,
                Role::Button,
                Some(icon(glyph, 20., l.p.call_foreground).into_any_element()),
                title,
                None,
                None,
                l,
            ),
            l,
        )
        .on_click(move |_, _, cx| {
            state::show_sheet(None, cx);
            run(cx);
        })
        .into_any_element()
    };
    let call = &seen.call;
    let mut rows = Vec::new();
    if system::CAMERA && !(seen.group && !call.video) {
        rows.push(if seen.camera_on {
            row(
                "more-voice",
                Icon::Phone,
                "Switch to voice call",
                state::toggle_camera,
            )
        } else {
            row(
                "more-video",
                Icon::Video,
                "Switch to video call",
                state::toggle_camera,
            )
        });
    }
    rows.push(row(
        "more-verify",
        Icon::ShieldCheck,
        "Verify this call",
        |cx| {
            state::show_sheet(Some(Sheet::Verify), cx);
        },
    ));
    if seen.group && seen.connected() {
        rows.push(row(
            "more-hand",
            Icon::Hand,
            if call.hand {
                "Lower hand"
            } else {
                "Raise hand"
            },
            state::toggle_hand,
        ));
        if seen.wide {
            rows.push(if seen.speaker_view {
                row(
                    "more-view",
                    Icon::Grid,
                    "Grid view",
                    state::toggle_speaker_view,
                )
            } else {
                row(
                    "more-view",
                    Icon::SpeakerView,
                    "Speaker view",
                    state::toggle_speaker_view,
                )
            });
        }
    }
    if seen.connected() {
        rows.push(row("more-move", Icon::Forward, "Move to…", |cx| {
            state::show_sheet(Some(Sheet::MoveTo), cx);
        }));
    }
    if seen.group {
        rows.push(row("more-people", Icon::Users, "Participants", |cx| {
            state::show_sheet(Some(Sheet::Participants), cx);
        }));
    }
    if !seen.wide {
        rows.push(row(
            "more-devices",
            Icon::Sliders,
            "Audio and video settings",
            |cx| {
                state::show_sheet(Some(Sheet::Devices), cx);
            },
        ));
    }
    let hang = key_label("mod+shift+h");
    let keys = if system::CAMERA {
        format!("Shortcuts: M mutes, V turns the camera on or off, Esc minimises, {hang} hangs up.")
    } else {
        format!("Shortcuts: M mutes, Esc minimises, {hang} hangs up.")
    };
    div()
        .flex()
        .flex_col()
        .pt_2()
        .child(sheet_group(rows, l))
        .children(seen.wide.then(|| sheet_note(keys, l)))
}

/// "Move to…": this account's other devices. The one chosen rings softly with "Continue the
/// call from {this device}"; picking it up there moves the call, and this device leaves by
/// itself (D-0319). Which of them is on just now isn't known: the call goes to the one named.
fn move_to(seen: &Seen, l: Look) -> Div {
    let body = div().flex().flex_col().pt_2();
    match &seen.others {
        None => body.child(sheet_note("Finding your devices…", l)),
        Some(Err(words)) => body.child(sheet_note(words.clone(), l)),
        Some(Ok(devices)) if devices.is_empty() => body.child(sheet_note(
            "You have no other devices. Link one in You → Devices.",
            l,
        )),
        Some(Ok(devices)) => {
            let count = devices.len();
            let rows = devices
                .iter()
                .enumerate()
                .map(|(i, device)| {
                    let id = device.id;
                    let subtitle: Option<SharedString> =
                        device.pending.then(|| "Finishing linking…".into());
                    pressable(
                        sheet_row(
                            ("move-to", i),
                            Role::Button,
                            None,
                            device.name.clone(),
                            subtitle,
                            None,
                            l,
                        )
                        .aria_position_in_set(i + 1)
                        .aria_size_of_set(count),
                        l,
                    )
                    .on_click(move |_, _, cx| state::move_to(id, cx))
                    .into_any_element()
                })
                .collect();
            body.child(sheet_group(rows, l)).child(sheet_note(
                "The device you pick rings while Songbird is open or running there. Pick up there and the call moves without a gap.",
                l,
            ))
        }
    }
}

/// "Verify this call": the four symbols both sides see, once the call's keys are known.
fn verify(seen: &Seen, l: Look) -> Div {
    let body = div().flex().flex_col().px_4().pt_2().gap_3();
    let Some(code) = seen.call.code else {
        return body.child(on_call(
            "verify-wait",
            "The code appears once the call connects.",
            dt::font::BODY_DESKTOP,
            20.,
            0.8,
            l,
        ));
    };
    let names: Vec<&str> = code.iter().map(|b| symbol(*b).1).collect();
    let compare = if seen.group {
        "Compare these with the others in the call. If they match, your call is end-to-end encrypted."
            .to_owned()
    } else {
        let first = seen.title.split_whitespace().next().unwrap_or(&seen.title);
        format!("Compare these with {first}. If they match, your call is end-to-end encrypted.")
    };
    body.child(
        div()
            .id("verify-code")
            .spoken(SharedString::from(format!("The call's code: {}", names.join(", "))))
            .flex()
            .justify_center()
            .gap_2()
            .children(code.iter().map(|b| {
                let (glyph, name) = symbol(*b);
                div()
                    .w(px(72.))
                    .py_2()
                    .flex()
                    .flex_col()
                    .items_center()
                    .gap_1()
                    .rounded(px(l.r.card))
                    .bg(wash(l.p.call_foreground, 0.07))
                    .child(div().text_size(px(32.)).line_height(px(40.)).child(glyph))
                    .child(text(name, dt::font::CAPTION, 16., l.p.call_foreground.opacity(0.8)))
            })),
    )
    .child(on_call("verify-compare", compare, dt::font::BODY_DESKTOP, 20., 1., l))
    .child(on_call(
        "verify-note",
        "The code is new for every call. Read it aloud to each other. If it doesn't match, end the call and call again.",
        dt::font::SMALL,
        18.,
        0.62,
        l,
    ))
}

/// "In this call": who waits to join (for the link's admin), then everyone in the call.
fn participants(seen: &Seen, l: Look, cx: &mut App) -> Div {
    let mut body = div().flex().flex_col();
    let admin = seen.call.link.as_ref().is_some_and(|link| link.admin);
    if admin && !seen.waiting.is_empty() {
        let rows = seen
            .waiting
            .iter()
            .enumerate()
            .map(|(i, (guest, name))| {
                let handle = guest.handle;
                let answers = div()
                    .flex()
                    .gap_2()
                    .child(
                        call_pill(("deny", i), None, "Deny", l)
                            .aria_label(SharedString::from(format!("Deny {name}")))
                            .h(px(32.))
                            .on_click(move |_, _, cx| state::admit(handle, false, cx)),
                    )
                    .child(
                        call_pill(("admit", i), None, "Admit", l)
                            .aria_label(SharedString::from(format!("Admit {name}")))
                            .h(px(32.))
                            .on_click(move |_, _, cx| state::admit(handle, true, cx)),
                    )
                    .into_any_element();
                sheet_row(
                    ("waiting", i),
                    Role::ListItem,
                    Some(avatar(guest.account, name, 36., l, cx).into_any_element()),
                    name.clone(),
                    Some("Asked to join".into()),
                    Some(answers),
                    l,
                )
                .into_any_element()
            })
            .collect();
        body = body.child(sheet_section("Waiting to join", l)).child(
            sheet_group(rows, l)
                .id("waiting-list")
                .role(Role::List)
                .aria_label("Waiting to join"),
        );
    }
    let count = seen.people.len() + 1;
    let notes =
        |muted: bool, hand: bool, unverified: bool, decrypting: bool| -> Option<SharedString> {
            let mut out = Vec::new();
            if hand {
                out.push("Hand raised");
            }
            if muted {
                out.push("Muted");
            }
            if unverified {
                out.push("Unverified");
            }
            if !decrypting {
                out.push("Can't decrypt");
            }
            (!out.is_empty()).then(|| out.join(" · ").into())
        };
    let mut rows = vec![
        sheet_row(
            "person-you",
            Role::ListItem,
            Some(avatar(seen.me.0, &seen.me.1, 36., l, cx).into_any_element()),
            format!(
                "{} (you)",
                if seen.me.1.is_empty() {
                    "You"
                } else {
                    &seen.me.1
                }
            ),
            notes(seen.call.muted, seen.call.hand, false, true),
            None,
            l,
        )
        .into_any_element(),
    ];
    for (i, p) in seen.people.iter().enumerate() {
        rows.push(
            sheet_row(
                ("person", i),
                Role::ListItem,
                Some(avatar(p.account.unwrap_or_default(), &p.name, 36., l, cx).into_any_element()),
                p.name.clone(),
                notes(p.muted, p.hand, p.unverified, p.decrypting),
                None,
                l,
            )
            .into_any_element(),
        );
    }
    body.child(sheet_section(
        if count == 1 {
            "1 person".to_owned()
        } else {
            format!("{count} people")
        },
        l,
    ))
    .child(
        sheet_group(rows, l)
            .id("people-list")
            .role(Role::List)
            .aria_label("In this call"),
    )
}

/// The sheet open over the call, if one is.
pub fn sheet(seen: &Seen, l: Look, cx: &mut App) -> Option<AnyElement> {
    let which = seen.sheet?;
    let (title, body) = match which {
        Sheet::Devices => ("Audio and video", devices(seen, l, cx)),
        Sheet::Share => ("Share your screen", share(l)),
        Sheet::More => ("More", more(seen, l)),
        Sheet::Verify => ("Verify this call", verify(seen, l)),
        Sheet::Participants => ("In this call", participants(seen, l, cx)),
        Sheet::MoveTo => ("Move to", move_to(seen, l)),
    };
    let panel = div()
        .id("call-sheet")
        .role(Role::Dialog)
        .aria_label(title)
        .on_click(|_, _, cx| cx.stop_propagation())
        .w(px(440.))
        .max_w_full()
        .max_h_full()
        .flex()
        .flex_col()
        .rounded(px(l.r.sheet))
        .bg(c(l.p.call_bg))
        .border_1()
        .border_color(wash(l.p.call_foreground, 0.16))
        .shadow(shadow(l.p.foreground, 0.3, 12., 32.))
        .overflow_hidden()
        .child(
            div()
                .flex_1()
                .min_h_0()
                .flex()
                .flex_col()
                .rounded(px(l.r.sheet))
                .bg(wash(l.p.call_foreground, 0.05))
                .child(
                    div()
                        .flex()
                        .flex_none()
                        .items_center()
                        .pl_4()
                        .pr_1()
                        .pt_1()
                        .child(
                            div()
                                .id("call-sheet-title")
                                .role(Role::Heading)
                                .aria_level(1)
                                .aria_label(title)
                                .flex_1()
                                .text_size(px(dt::font::TITLE))
                                .line_height(px(22.))
                                .font_weight(FontWeight::SEMIBOLD)
                                .text_color(c(l.p.call_foreground))
                                .child(title),
                        )
                        .child(
                            call_icon_btn("call-sheet-close", Icon::Close, "Close", 44., l)
                                .on_click(|_, _, cx| state::show_sheet(None, cx)),
                        ),
                )
                .child(
                    div()
                        .id("call-sheet-body")
                        .flex_1()
                        .min_h_0()
                        .max_h(px(460.))
                        .overflow_y_scroll()
                        .pb_4()
                        .child(body),
                ),
        );
    Some(
        div()
            .id("call-sheet-scrim")
            .absolute()
            .inset_0()
            .occlude()
            .bg(wash(l.p.call_bg, 0.55))
            .flex()
            .items_center()
            .justify_center()
            .pt_6()
            .px_6()
            .pb(px(if seen.wide { 96. } else { 24. }))
            .on_click(|_, _, cx| state::show_sheet(None, cx))
            .child(panel)
            .into_any_element(),
    )
}
