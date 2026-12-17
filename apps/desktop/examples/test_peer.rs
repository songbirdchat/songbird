//! A headless account on the development backend, for checking the desktop app against real
//! peers: the phone that links the desktop, and friends that write to it and call it. It is
//! the real core with no screen, never a mock.
//!
//! ```text
//! SONGBIRD_DEV_ENDPOINT=target/dev-tls/endpoint.json PEER_DIR=/tmp/phone PEER_NAME=ana \
//!   PEER_INVITE=<code> cargo run --features dev-tls --example test_peer
//! ```
//!
//! `PEER_SHOWN` is the name people see (the username with a capital, when unset);
//! `PEER_DEVICE` what this account's other devices call this one ("Ana's iPhone").
//!
//! It registers once (`PEER_DIR` keeps the account), answers a first message with a text,
//! answers calls, and follows commands appended as lines to `PEER_DIR/commands`:
//!
//! ```text
//! link <SONGBIRD:LINK:…>      link the device showing that code (the desktop)
//! find <username>             the chat the next commands go to
//! say <text>                  a text
//! reply <text>                a text answering the last message received
//! react <emoji>               on the last message received
//! typing on|off               the typing indicator
//! read                        mark the chat read
//! location                    a place
//! live [minutes]              share a live location (15 unless 60 or 480), from Bucharest
//! goto <lat> <lon>            move this account's live locations there
//! unlive                      stop them
//! ingroup                     the next commands go to the last group made
//! ask                         ask the chat where everyone is (D-0325)
//! poll <question>|<a>|<b>     a poll
//! nudge                       a nudge
//! group <title>               a group with the chat's account, with three messages
//! space <title>               a space holding the last group made
//! call voice|video            ring the chat's account
//! camera on                   a moving test pattern as this peer's camera
//! hangup                      end the call
//! pin <digits>                set the account's PIN (the link then asks for it)
//! answer on|off               answer calls by itself, or let them ring (`PEER_ANSWER=off`
//!                             starts it off)
//! pickup                      answer the call ringing now
//! decline                     decline the call ringing now
//! switch                      carry on here the call going on on another of this
//!                             account's devices (D-0319)
//! move [name]                 ask another of this account's devices (the first whose name
//!                             starts with [name]) to carry the call on
//! devices                     this account's devices
//! member <username>           someone else in the next group made
//! groupcall voice|video       start or join the last group's call
//! calllink <name>             make a call link with a lobby; its address goes to the log
//! join <url>                  join a call link
//! admit | deny                answer the first person waiting in this peer's link's lobby
//! mute on|off, hand on|off    in the call
//! joingroup <group link>      join a group by its invite link, or ask to
//! grouphoto <group hex> <file> set that group's photo from a picture file
//! star                        star the last message received (synced to linked devices)
//! unblock                     unblock everyone this account blocked
//! settings                    print the synced settings and the contacts' names
//! set <setting> <value>       change one synced setting
//! savecontact <name>          save the open chat's person as a contact named <name>
//! scene <file>                the chat's scene from a picture or video file, for both
//! photo [caption]             a photo (a picture drawn here), with a caption
//! album <n> [caption]         n photos as one album (2 to 30)
//! document                    a text document
//! voice                       a voice message: three seconds of a falling tone
//! viewonce                    a photo to view once
//! sticker <n>                 the built-in pack's sticker n (0 to 11)
//! gif [search]                the first GIF the privacy proxy finds (trending without words)
//! event <title>               an event tomorrow at six in the evening, for two hours
//! contact <username>          that account's contact card
//! vote <n>                    vote for option n of the last poll received
//! rsvp going|maybe|declined   answer the last event received
//! ```
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::print_stdout,
    clippy::as_conversions,
    clippy::cast_possible_truncation,
    clippy::cast_precision_loss,
    clippy::too_many_lines,
    reason = "a test tool: it stops loudly, prints what it does, and computes a tone in floats"
)]

use std::collections::HashSet;
use std::io::{BufRead as _, Seek as _};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use songbird_desktop::core::media::{AudioInput, LiveKitMedia};
use songbird_session::{
    CallMedia, CallPhase, Config, Core, CoreEvent, Endpoint, Found, Lifecycle, OutgoingFile,
    Platform, PlatformError, Received, Rsvp, VaultKey, blurhash_of_pixels,
};

/// The sample rate of the tone this peer speaks with.
const RATE: u32 = 48_000;

/// The vault key in a file of the peer's own directory.
#[derive(Debug)]
struct FileKey(PathBuf);

impl Platform for FileKey {
    fn vault_key(&self) -> Result<VaultKey, PlatformError> {
        if let Ok(bytes) = std::fs::read(&self.0) {
            let key: [u8; 32] = bytes
                .as_slice()
                .try_into()
                .map_err(|_| PlatformError::Refused("the kept key is damaged".into()))?;
            return Ok(VaultKey::new(key));
        }
        let mut key = [0u8; 32];
        aws_lc_rs::rand::SecureRandom::fill(&aws_lc_rs::rand::SystemRandom::new(), &mut key)
            .map_err(|_| PlatformError::Unavailable("no randomness".into()))?;
        std::fs::write(&self.0, key).map_err(|e| PlatformError::Unavailable(e.to_string()))?;
        Ok(VaultKey::new(key))
    }
}

fn main() {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .unwrap();
    runtime.block_on(run());
}

async fn run() {
    let endpoint_path = std::env::var("SONGBIRD_DEV_ENDPOINT").expect("SONGBIRD_DEV_ENDPOINT");
    let endpoint =
        Endpoint::from_json(&std::fs::read(endpoint_path).unwrap()).expect("endpoint.json");
    let dir = PathBuf::from(std::env::var("PEER_DIR").expect("PEER_DIR"));
    std::fs::create_dir_all(&dir).unwrap();
    let name = std::env::var("PEER_NAME").expect("PEER_NAME");
    let media = Arc::new(LiveKitMedia::new(AudioInput::Pcm {
        sample_rate: RATE,
        channels: 1,
    }));
    let core = Core::start(
        Arc::new(FileKey(dir.join("vault-key"))),
        Config {
            data_dir: dir.join("data"),
            endpoint,
            media: Some(Arc::clone(&media) as Arc<dyn CallMedia>),
            headless: false,
        },
    )
    .unwrap();
    let mut events = core.events();
    let mut life = core.lifecycle().changes();
    loop {
        match core.lifecycle().get() {
            Lifecycle::Starting => {
                life.next().await;
            }
            Lifecycle::Ready => break,
            other => panic!("the peer's core didn't start: {other:?}"),
        }
    }
    if core.account().get().is_none() {
        let invite = std::env::var("PEER_INVITE").ok();
        core.register_with_username(invite, name.clone())
            .await
            .unwrap();
        loop {
            if matches!(events.recv().await, Ok(CoreEvent::Published)) {
                break;
            }
        }
        // The name people see: the username with its first letter upper case.
        let shown: String = std::env::var("PEER_SHOWN").unwrap_or_else(|_| {
            name.chars()
                .enumerate()
                .map(|(i, ch)| if i == 0 { ch.to_ascii_uppercase() } else { ch })
                .collect()
        });
        if let Err(e) = core.set_profile(shown, String::new()).await {
            println!("PEER profile failed: {e}");
        }
        println!("PEER registered @{name}");
    }
    println!("PEER READY @{name}");

    // The tone plays for as long as the peer runs.
    let _tone = tone(&media);
    let commands = dir.join("commands");
    if !commands.exists() {
        std::fs::write(&commands, b"").unwrap();
    }
    let mut at = std::fs::metadata(&commands).map(|m| m.len()).unwrap_or(0);
    let mut poll = tokio::time::interval(Duration::from_millis(400));
    let mut calls = core.call().changes();
    let mut away = core.live_elsewhere().changes();
    // What the account's other devices show when a call moves to or from this one (D-0319).
    if let Ok(device) = std::env::var("PEER_DEVICE") {
        core.set_device_name(&device);
    }
    let mut greeted: HashSet<[u8; 16]> = HashSet::new();
    let mut chat: Option<[u8; 16]> = None;
    let mut last: Option<([u8; 16], [u8; 16], [u8; 16])> = None;
    let mut group: Option<[u8; 16]> = None;
    let mut camera: Option<tokio::task::JoinHandle<()>> = None;
    let quiet = std::env::var("PEER_QUIET").is_ok();
    let mut answers = std::env::var("PEER_ANSWER").map_or(true, |v| v != "off");
    let mut members: Vec<[u8; 16]> = Vec::new();

    loop {
        tokio::select! {
            e = events.recv() => {
                let Ok(CoreEvent::Received(Received::Message(m))) = e else { continue };
                println!("PEER GOT a message in {} from {}", hex(&m.chat), hex(&m.author));
                last = Some((m.chat, m.author, m.id));
                if chat.is_none() {
                    chat = Some(m.chat);
                }
                if !quiet && greeted.insert(m.author) {
                    let _ = core.accept_request(m.author).await;
                    if let Err(e) = core.send_text(m.chat, format!("Hello from {name} 👋"), None).await {
                        println!("PEER couldn't answer: {e}");
                    }
                }
            }
            a = away.next() => {
                let Some(a) = a else { continue };
                match a {
                    Some(live) => println!(
                        "PEER AWAY on {:?} asked={} video={}",
                        live.device_name, live.asked, live.video
                    ),
                    None => println!("PEER AWAY none"),
                }
            }
            c = calls.next() => {
                let Some(Some(s)) = c else { continue };
                println!(
                    "PEER CALL {:?} video={} participants={} waiting={} elsewhere={:?} moving_to={:?} carried_from={:?}",
                    s.phase,
                    s.video,
                    s.participants.len(),
                    s.link.as_ref().map_or(0, |l| l.waiting.len()),
                    s.elsewhere,
                    s.moving_to,
                    s.carried_from,
                );
                if s.phase == CallPhase::Incoming && answers {
                    match core.answer_call().await {
                        Ok(()) => println!("PEER answered"),
                        Err(e) => println!("PEER couldn't answer: {e}"),
                    }
                }
                if matches!(s.phase, CallPhase::Ended(_)) {
                    if let Some(c) = camera.take() {
                        c.abort();
                    }
                }
            }
            _ = poll.tick() => {
                for line in new_lines(&commands, &mut at) {
                    let (verb, rest) = line.split_once(' ').unwrap_or((line.as_str(), ""));
                    let rest = rest.trim();
                    let result: Result<String, String> = match (verb, chat) {
                        ("link", _) => core.link_device(rest.to_owned()).await
                            .map(|()| "linked the device".to_owned()).map_err(|e| e.to_string()),
                        ("pin", _) => core.set_pin(rest.to_owned()).await
                            .map(|()| "PIN set".to_owned()).map_err(|e| e.to_string()),
                        ("find", _) => match core.find(rest.to_owned()).await {
                            Ok(Found::Account { account, username }) => {
                                chat = Some(account);
                                Ok(format!("found @{username} {}", hex(&account)))
                            }
                            Ok(other) => Err(format!("found {other:?}")),
                            Err(e) => Err(e.to_string()),
                        },
                        ("joingroup", _) => core.join_by_link(rest.to_owned()).await
                            .map(|found| format!("joined or asked: {found:?}")).map_err(|e| e.to_string()),
                        ("grouphoto", _) => {
                            let (id, path) = rest.split_once(' ').unwrap_or((rest, ""));
                            let gid: Option<[u8; 16]> = (0..16)
                                .map(|i| id.get(i * 2..i * 2 + 2).and_then(|b| u8::from_str_radix(b, 16).ok()))
                                .collect::<Option<Vec<u8>>>()
                                .and_then(|v| v.try_into().ok());
                            let jpeg = std::fs::read(path.trim()).ok()
                                .and_then(|bytes| songbird_desktop::core::picture::avatar_jpeg(&bytes));
                            match (gid, jpeg) {
                                (Some(gid), Some(jpeg)) => core.set_group_photo(gid, Some(jpeg)).await
                                    .map(|()| "set the group photo".to_owned()).map_err(|e| e.to_string()),
                                _ => Err("grouphoto <group hex> <picture file>".to_owned()),
                            }
                        }
                        ("hangup", _) => core.hang_up()
                            .map(|()| "hung up".to_owned()).map_err(|e| e.to_string()),
                        ("camera", _) => {
                            camera = Some(test_pattern(Arc::clone(&media)));
                            Ok("camera on".to_owned())
                        }
                        ("answer", _) => {
                            answers = rest != "off";
                            Ok(format!("answers calls: {answers}"))
                        }
                        ("switch", _) => core.switch_here().await
                            .map(|_| "switched the call here".to_owned()).map_err(|e| e.to_string()),
                        ("move", _) => match core.devices().await {
                            Ok(devices) => {
                                let to = devices.iter().find(|d| {
                                    !d.this_device && (rest.is_empty() || d.name.starts_with(rest))
                                });
                                match to {
                                    Some(d) => core.move_call_to(d.id).await
                                        .map(|()| format!("asked {} to carry the call on", d.name))
                                        .map_err(|e| e.to_string()),
                                    None => Err(format!("no other device named {rest:?}")),
                                }
                            }
                            Err(e) => Err(e.to_string()),
                        },
                        ("devices", _) => core.devices().await
                            .map(|all| all.iter().map(|d| format!("{}{}", d.name, if d.this_device { " (this)" } else { "" }))
                                .collect::<Vec<_>>().join(", "))
                            .map_err(|e| e.to_string()),
                        ("pickup", _) => core.answer_call().await
                            .map(|()| "answered".to_owned()).map_err(|e| e.to_string()),
                        ("decline", _) => core.decline_call()
                            .map(|()| "declined".to_owned()).map_err(|e| e.to_string()),
                        ("member", _) => match core.find(rest.to_owned()).await {
                            Ok(Found::Account { account, username }) => {
                                members.push(account);
                                Ok(format!("@{username} joins the next group"))
                            }
                            Ok(other) => Err(format!("found {other:?}")),
                            Err(e) => Err(e.to_string()),
                        },
                        ("groupcall", _) => match group {
                            Some(gid) => core.start_group_call(gid, rest == "video").await
                                .map(|_| "group calling".to_owned()).map_err(|e| e.to_string()),
                            None => Err("make a group first".to_owned()),
                        },
                        ("calllink", _) => core.create_call_link(rest.to_owned(), true, true).await
                            .map(|l| format!("call link {}", l.url)).map_err(|e| e.to_string()),
                        ("join", _) => core.join_call_link(rest.to_owned()).await
                            .map(|_| "joining the link".to_owned()).map_err(|e| e.to_string()),
                        ("admit" | "deny", _) => {
                            let waiting = core.call().get()
                                .and_then(|c| c.link).and_then(|l| l.waiting.first().cloned());
                            match waiting {
                                Some(g) => core.admit(g.handle, verb == "admit").await
                                    .map(|()| format!("{verb} {}", g.name)).map_err(|e| e.to_string()),
                                None => Err("nobody waits".to_owned()),
                            }
                        }
                        ("mute", _) => core.set_muted(rest == "on")
                            .map(|()| format!("muted: {rest}")).map_err(|e| e.to_string()),
                        ("hand", _) => core.set_hand(rest == "on")
                            .map(|()| format!("hand: {rest}")).map_err(|e| e.to_string()),
                        ("space", _) => match group {
                            Some(gid) => match core.create_community(rest.to_owned(), chat.into_iter().collect()).await {
                                Ok(cid) => core.community_add_group(cid, gid).await
                                    .map(|()| "made a space".to_owned()).map_err(|e| e.to_string()),
                                Err(e) => Err(e.to_string()),
                            },
                            None => Err("make a group first".to_owned()),
                        },
                        ("unblock", _) => match core.blocked().await {
                            Ok(accounts) => {
                                let mut done = Ok(format!("unblocked {}", accounts.len()));
                                for account in accounts {
                                    if let Err(e) = core.unblock(account).await {
                                        done = Err(e.to_string());
                                    }
                                }
                                done
                            }
                            Err(e) => Err(e.to_string()),
                        },
                        ("settings", _) => {
                            let s = core.settings().get();
                            Ok(format!(
                                "settings theme={:?} read_receipts={} typing={} groups_add={:?} requests={} tone={} ringtone={} wallpaper={} animations={} nudges={} keep_archived={} enter_sends={} hd={} auto_video={:?} lists={:?} broadcasts={} reactions={:?} timer={:?} icon={} presence={:?} contacts={}",
                                s.theme, s.read_receipts, s.typing_indicators, s.groups_add, s.message_requests,
                                s.message_tone, s.ringtone, s.chat_wallpaper, s.animations, s.nudges, s.keep_archived,
                                s.enter_sends, s.hd_uploads, s.auto_video, s.lists, s.broadcasts.len(),
                                s.default_reactions, s.default_timer, s.app_icon, core.presence().get(),
                                core.contacts().get().iter().map(|c| c.name.clone()).collect::<Vec<_>>().join("|"),
                            ))
                        }
                        ("set", _) => {
                            let (what, value) = rest.split_once(' ').unwrap_or((rest, ""));
                            let on = value == "on";
                            let mut s = core.settings().get();
                            let known = match what {
                                "receipts" => { s.read_receipts = on; true }
                                "typing" => { s.typing_indicators = on; true }
                                "animations" => { s.animations = on; true }
                                "nudges" => { s.nudges = on; true }
                                "tone" => { s.message_tone = value.to_owned(); true }
                                "wallpaper" => { s.chat_wallpaper = value.parse().unwrap_or(0); true }
                                "theme" => {
                                    s.theme = match value {
                                        "light" => songbird_session::ThemeChoice::Light,
                                        "dark" => songbird_session::ThemeChoice::Dark,
                                        "contrast" => songbird_session::ThemeChoice::HighContrast,
                                        _ => songbird_session::ThemeChoice::System,
                                    };
                                    true
                                }
                                _ => false,
                            };
                            if known {
                                core.set_settings(s).await
                                    .map(|()| format!("set {what} {value}")).map_err(|e| e.to_string())
                            } else {
                                Err(format!("unknown setting: {what}"))
                            }
                        }
                        ("star", _) => match last {
                            Some((c, author, id)) => core.set_starred(c, author, id, rest != "off")
                                .map(|()| "starred".to_owned()).map_err(|e| e.to_string()),
                            None => Err("nothing to star".to_owned()),
                        },
                        (_, None) => Err("no chat yet: find <username> first".to_owned()),
                        ("savecontact", Some(c)) => {
                            let username = core.known(c).await.map(|k| k.username).unwrap_or_default();
                            core.save_contact(songbird_session::SavedContact {
                                name: rest.to_owned(),
                                username,
                                ..Default::default()
                            }).map(|id| format!("saved contact {id}")).map_err(|e| e.to_string())
                        }
                        ("say", Some(c)) => core.send_text(c, rest.to_owned(), None).await
                            .map(|_| "said it".to_owned()).map_err(|e| e.to_string()),
                        ("reply", Some(c)) => core
                            .send_text(c, rest.to_owned(), last.map(|(_, author, id)| (author, id))).await
                            .map(|_| "replied".to_owned()).map_err(|e| e.to_string()),
                        ("react", Some(_)) => match last {
                            Some((c, author, id)) => core.react(c, author, id, rest.to_owned()).await
                                .map(|()| "reacted".to_owned()).map_err(|e| e.to_string()),
                            None => Err("nothing to react to".to_owned()),
                        },
                        ("typing", Some(c)) => core.typing(c, rest == "on").await
                            .map(|()| "typing sent".to_owned()).map_err(|e| e.to_string()),
                        ("read", Some(c)) => core.mark_read(c).await
                            .map(|()| "marked read".to_owned()).map_err(|e| e.to_string()),
                        ("location", Some(c)) => core
                            .send_location(c, 44.4268, 26.1025, "Piața Universității".into(), "Bucharest".into()).await
                            .map(|_| "sent a place".to_owned()).map_err(|e| e.to_string()),
                        ("live", Some(c)) => {
                            let minutes: u32 = rest.parse().unwrap_or(15);
                            core.start_live_location(c, 44.4268, 26.1025, 8., minutes * 60).await
                                .map(|_| "sharing live".to_owned()).map_err(|e| e.to_string())
                        }
                        ("goto", _) => {
                            let mut at = rest.split_whitespace().filter_map(|v| v.parse::<f64>().ok());
                            match (at.next(), at.next()) {
                                (Some(lat), Some(lon)) => core.live_location_moved(lat, lon, 8.).await
                                    .map(|n| format!("moved {n} shares")).map_err(|e| e.to_string()),
                                _ => Err("goto <lat> <lon>".to_owned()),
                            }
                        }
                        ("unlive", _) => core.stop_all_live_locations().await
                            .map(|()| "stopped sharing".to_owned()).map_err(|e| e.to_string()),
                        ("ingroup", _) => match group {
                            Some(g) => {
                                chat = Some(g);
                                Ok("the next commands go to the group".to_owned())
                            }
                            None => Err("no group made yet".to_owned()),
                        },
                        ("ask", Some(c)) => core.request_location(c).await
                            .map(|_| "asked for locations".to_owned()).map_err(|e| e.to_string()),
                        ("poll", Some(c)) => {
                            let mut parts = rest.split('|').map(str::to_owned);
                            let question = parts.next().unwrap_or_default();
                            core.send_poll(c, question, parts.collect(), false).await
                                .map(|_| "sent a poll".to_owned()).map_err(|e| e.to_string())
                        }
                        ("nudge", Some(c)) => core.nudge(c).await
                            .map(|_| "nudged".to_owned()).map_err(|e| e.to_string()),
                        ("group", Some(c)) => match core.create_group(rest.to_owned(), std::iter::once(c).chain(members.drain(..)).collect()).await {
                            Ok(gid) => {
                                group = Some(gid);
                                for t in ["Who's bringing the tent?", "I can drive on Saturday, there's room for three.", "Let's leave at 9"] {
                                    tokio::time::sleep(Duration::from_millis(700)).await;
                                    let _ = core.send_text(gid, t.into(), None).await;
                                }
                                Ok(format!("made the group {}", hex(&gid)))
                            }
                            Err(e) => Err(e.to_string()),
                        },
                        ("call", Some(c)) => core.start_call(c, rest == "video").await
                            .map(|_| "calling".to_owned()).map_err(|e| e.to_string()),
                        // The chat's scene from a picture or a short video's file, for both.
                        ("scene", Some(c)) => match std::fs::read(rest) {
                            Ok(bytes) => core
                                .scene_from_photo(
                                    c,
                                    songbird_session::SceneImage { bytes, width: 180, height: 320 },
                                    songbird_session::SceneFrame { strength: 60, ..songbird_session::SceneFrame::default() },
                                    true,
                                )
                                .await
                                .map(|_| "set the scene for both".to_owned())
                                .map_err(|e| e.to_string()),
                            Err(e) => Err(e.to_string()),
                        },
                        ("photo", Some(c)) => core.send_files(c, vec![picture(1, 1200, 800)], rest.to_owned()).await
                            .map(|_| "sent a photo".to_owned()).map_err(|e| e.to_string()),
                        ("album", Some(c)) => {
                            let (n, caption) = rest.split_once(' ').unwrap_or((rest, ""));
                            let n: u32 = n.parse().unwrap_or(4).clamp(2, 30);
                            let files = (0..n).map(|i| picture(i + 2, if i % 2 == 0 { 1200 } else { 800 }, 900)).collect();
                            core.send_files(c, files, caption.to_owned()).await
                                .map(|_| format!("sent an album of {n}")).map_err(|e| e.to_string())
                        }
                        ("document", Some(c)) => core.send_files(c, vec![document()], String::new()).await
                            .map(|_| "sent a document".to_owned()).map_err(|e| e.to_string()),
                        ("voice", Some(c)) => core.send_files(c, vec![voice_note()], String::new()).await
                            .map(|_| "sent a voice message".to_owned()).map_err(|e| e.to_string()),
                        ("viewonce", Some(c)) => core.send_view_once(c, picture(7, 900, 1200)).await
                            .map(|_| "sent a photo to view once".to_owned()).map_err(|e| e.to_string()),
                        ("sticker", Some(c)) => core.send_sticker(c, None, rest.parse().unwrap_or(0)).await
                            .map(|_| "sent a sticker".to_owned()).map_err(|e| e.to_string()),
                        ("gif", Some(c)) => match core.gifs(rest.to_owned(), 0).await {
                            Ok(page) => match page.gifs.first() {
                                Some(g) => match core.gif_file(g.gif.clone()).await {
                                    Ok(bytes) => {
                                        let file = OutgoingFile {
                                            bytes,
                                            mime: "image/gif".to_owned(),
                                            name: "GIF.gif".to_owned(),
                                            width: g.width,
                                            height: g.height,
                                            gif: true,
                                            ..OutgoingFile::default()
                                        };
                                        core.send_files(c, vec![file], String::new()).await
                                            .map(|_| "sent a GIF".to_owned()).map_err(|e| e.to_string())
                                    }
                                    Err(e) => Err(e.to_string()),
                                },
                                None => Err("the proxy found no GIF".to_owned()),
                            },
                            Err(e) => Err(e.to_string()),
                        },
                        ("event", Some(c)) => {
                            let now = std::time::SystemTime::now()
                                .duration_since(std::time::UNIX_EPOCH).unwrap().as_millis() as u64;
                            let day = 86_400_000;
                            // Tomorrow at 18:00 UTC: plain enough for a test.
                            let start = (now / day + 1) * day + 18 * 3_600_000;
                            core.send_event(c, rest.to_owned(), "Bring something to sit on.".to_owned(),
                                start, start + 2 * 3_600_000, "Grădina Botanică, Bucharest".to_owned()).await
                                .map(|_| "sent an event".to_owned()).map_err(|e| e.to_string())
                        }
                        ("contact", Some(c)) => match core.find(rest.to_owned()).await {
                            Ok(Found::Account { account, username }) => core
                                .send_contact(c, Some(account), username.clone(), username).await
                                .map(|_| "sent a contact".to_owned()).map_err(|e| e.to_string()),
                            Ok(other) => Err(format!("found {other:?}")),
                            Err(e) => Err(e.to_string()),
                        },
                        ("vote", Some(_)) => match last {
                            Some((c, author, id)) => core.vote(c, author, id, vec![rest.parse().unwrap_or(0)]).await
                                .map(|()| "voted".to_owned()).map_err(|e| e.to_string()),
                            None => Err("no poll to vote in".to_owned()),
                        },
                        ("rsvp", Some(_)) => match last {
                            Some((c, author, id)) => {
                                let answer = match rest { "maybe" => Rsvp::Maybe, "declined" => Rsvp::Declined, _ => Rsvp::Going };
                                core.rsvp(c, author, id, answer).await
                                    .map(|()| "answered".to_owned()).map_err(|e| e.to_string())
                            }
                            None => Err("no event to answer".to_owned()),
                        },
                        _ => Err(format!("unknown command: {line}")),
                    };
                    match result {
                        Ok(done) => println!("PEER {done}"),
                        Err(e) => println!("PEER FAILED {verb}: {e}"),
                    }
                }
            }
        }
    }
}

/// The complete lines appended to `path` since byte `at`.
fn new_lines(path: &Path, at: &mut u64) -> Vec<String> {
    let Ok(mut file) = std::fs::File::open(path) else {
        return Vec::new();
    };
    if file.seek(std::io::SeekFrom::Start(*at)).is_err() {
        return Vec::new();
    }
    let mut out = Vec::new();
    let mut reader = std::io::BufReader::new(file);
    loop {
        let mut line = String::new();
        match reader.read_line(&mut line) {
            Ok(n) if n > 0 && line.ends_with('\n') => {
                *at += n as u64;
                let line = line.trim().to_owned();
                if !line.is_empty() {
                    out.push(line);
                }
            }
            _ => break,
        }
    }
    out
}

/// Sends a 440 Hz tone into whatever call `media` is in, until the task is aborted.
fn tone(media: &Arc<LiveKitMedia>) -> tokio::task::JoinHandle<()> {
    let media = Arc::clone(media);
    tokio::spawn(async move {
        let mut n: u64 = 0;
        let mut tick = tokio::time::interval(Duration::from_millis(10));
        loop {
            tick.tick().await;
            let pcm: Vec<i16> = (0..u64::from(RATE / 100))
                .map(|i| {
                    let t = (n + i) as f64 / f64::from(RATE);
                    (8000.0 * (2.0 * std::f64::consts::PI * 440.0 * t).sin()) as i16
                })
                .collect();
            n += u64::from(RATE / 100);
            media.send_pcm(&pcm).await;
        }
    })
}

/// A moving checkerboard into the call's camera track, 640x480 at 15 frames a second.
fn test_pattern(media: Arc<LiveKitMedia>) -> tokio::task::JoinHandle<()> {
    tokio::spawn(async move {
        if let Err(e) = media.set_camera(true).await {
            println!("PEER camera failed: {e}");
            return;
        }
        let (w, h) = (640u32, 480u32);
        let chroma = vec![128u8; (w * h / 2) as usize];
        let mut tick = tokio::time::interval(Duration::from_millis(66));
        let mut n = 0u32;
        loop {
            tick.tick().await;
            let luma: Vec<u8> = (0..h)
                .flat_map(|y| {
                    (0..w).map(move |x| {
                        if ((x + n * 4) / 40 + y / 40) % 2 == 0 {
                            220
                        } else {
                            40
                        }
                    })
                })
                .collect();
            let _sent =
                media.send_camera((w, h), (&luma, w), (&chroma, w), 0, i64::from(n) * 66_000);
            n += 1;
        }
    })
}

/// A picture drawn here: soft bands of colour that differ by `seed`, as a JPEG photo with its
/// blurred stand-in.
fn picture(seed: u32, width: u32, height: u32) -> OutgoingFile {
    let hue = (seed * 67 % 360) as f32;
    let pixels = image::RgbImage::from_fn(width, height, |x, y| {
        let t = x as f32 / width as f32;
        let u = y as f32 / height as f32;
        let wave = ((t * 6.0 + u * 3.0 + seed as f32).sin() + 1.0) / 2.0;
        let shade = |shift: f32| {
            let a = ((hue + shift) / 360.0 * std::f32::consts::TAU).sin() * 0.5 + 0.5;
            (60.0 + 150.0 * (a * 0.7 + wave * 0.3) * (1.0 - u * 0.4)) as u8
        };
        image::Rgb([shade(0.0), shade(120.0), shade(240.0)])
    });
    let small = image::imageops::thumbnail(&pixels, 32, 32 * height / width);
    let blurhash = blurhash_of_pixels(small.as_raw(), small.width(), small.height());
    let mut bytes = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, 85)
        .encode_image(&pixels)
        .unwrap();
    OutgoingFile {
        bytes,
        mime: "image/jpeg".to_owned(),
        name: format!("Photo {seed}.jpg"),
        width,
        height,
        blurhash,
        ..OutgoingFile::default()
    }
}

/// A short text document.
fn document() -> OutgoingFile {
    OutgoingFile {
        bytes: b"Trip plan\n\nSaturday: leave at 9, Sinaia by noon.\nSunday: back by six.\n"
            .to_vec(),
        mime: "text/plain".to_owned(),
        name: "Trip plan.txt".to_owned(),
        ..OutgoingFile::default()
    }
}

/// A voice message: three seconds of a tone falling from 660 to 330 Hz, swelling and fading,
/// as 16 kHz mono WAV with its waveform.
fn voice_note() -> OutgoingFile {
    let rate = 16_000u32;
    let n = rate * 3;
    let mut phase = 0.0f64;
    let samples: Vec<i16> = (0..n)
        .map(|i| {
            let t = f64::from(i) / f64::from(n);
            phase += 2.0 * std::f64::consts::PI * (660.0 - 330.0 * t) / f64::from(rate);
            let swell = (t * std::f64::consts::PI * 3.0).sin().abs();
            (9000.0 * swell * phase.sin()) as i16
        })
        .collect();
    let waveform = samples
        .chunks(samples.len() / 48)
        .take(48)
        .map(|c| (c.iter().map(|s| i32::from(*s).abs()).max().unwrap_or(0) * 255 / 9000) as u8)
        .collect();
    let data = (samples.len() * 2) as u32;
    let mut wav = Vec::with_capacity(44 + data as usize);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&rate.to_le_bytes());
    wav.extend_from_slice(&(rate * 2).to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data.to_le_bytes());
    for s in &samples {
        wav.extend_from_slice(&s.to_le_bytes());
    }
    OutgoingFile {
        bytes: wav,
        mime: "audio/wav".to_owned(),
        name: "voice.wav".to_owned(),
        duration_ms: 3000,
        voice: true,
        waveform,
        ..OutgoingFile::default()
    }
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}
