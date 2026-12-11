//! Storage and data (SET-15): what Songbird keeps on this computer and the files to delete,
//! what it moved over the network, calls on less data, media auto-download and upload
//! quality.
//!
//! Who acts on each: the core counts the traffic and deletes the files; the call layer starts
//! a call on less data when "Use less data for calls" is on; the core fetches a message's
//! files by the auto-download switches (a computer counts as Wi-Fi; the mobile data column is
//! the same synced setting on the phones); the sender sizes photos by the upload quality.

use std::collections::HashSet;
use std::rc::Rc;

use gpui_kit::{
    AnyElement, AnyView, App, Context, FontWeight, Role, SharedString, Subscription, Window, div,
    prelude::*, px,
};
use songbird_design_tokens as dt;
use songbird_session::{CoreError, NetworkUsage, Settings, StoredFile, StoredKind};

use super::parts::{account_id, change, column, settings, size, switch_row};
use crate::core::model::{model, run};
use crate::design::parts::Spoken as _;
use crate::design::{
    INSET_AVATAR, INSET_TILE, Icon, Look, avatar, button, c, card, empty_state, footnote, group,
    icon, icon_tile, look, overlay, ring, row, section_title, segmented, spinner, text, toast,
    toggle,
};
use crate::shell::nav;
use crate::shell::page::page as frame;
use crate::you::Setting;

pub(super) fn page(cx: &mut App) -> AnyView {
    cx.new(|cx| {
        let mut this = Storage {
            used: None,
            traffic: None,
            _model: cx.observe(&model(cx), |_, _, cx| cx.notify()),
        };
        this.load(cx);
        this
    })
    .into()
}

/// The page itself: two totals it asks the core for, and the settings.
struct Storage {
    used: Option<u64>,
    traffic: Option<u64>,
    _model: Subscription,
}

impl Storage {
    fn load(&mut self, cx: &mut Context<Self>) {
        run(
            cx,
            |core| async move {
                let used = core
                    .stored_files()
                    .await
                    .map(|files| files.iter().map(|f| f.bytes).sum::<u64>());
                let traffic = core.network_usage().await.map(|u| total(&u));
                (used, traffic)
            },
            |this, (used, traffic): (Result<u64, CoreError>, Result<u64, CoreError>), cx| {
                this.used = used.ok();
                this.traffic = traffic.ok();
                cx.notify();
            },
        );
    }
}

/// Everything sent and received.
const fn total(u: &NetworkUsage) -> u64 {
    u.messages_sent
        + u.messages_received
        + u.media_sent
        + u.media_received
        + u.calls_sent
        + u.calls_received
}

impl Render for Storage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let s = settings(cx);
        let used = match self.used {
            Some(0) => "Nothing stored yet".to_owned(),
            Some(bytes) => format!("{} used by Songbird", size(bytes)),
            None => "Counting…".to_owned(),
        };
        let traffic = self.traffic.map_or_else(
            || "Counting…".to_owned(),
            |t| format!("{} sent and received", size(t)),
        );
        let proxy = s.proxy.as_deref().map_or_else(
            || "Connecting directly".to_owned(),
            |p| format!("Going through {}", proxy_host(p)),
        );
        let me = cx.entity().downgrade();
        let quality: [SharedString; 2] = ["Standard".into(), "HD".into()];
        let body = column()
            .child(div().pt_4().child(group(
                [
                    row("manage-storage", "Manage storage")
                        .subtitle(used)
                        .tile(Icon::HardDrive)
                        .chevron()
                        .on_click(move |_, _, cx| {
                            let me = me.clone();
                            let view = manage(
                                move |cx| {
                                    // Back on this page, the total is what's left.
                                    let _gone = me.update(cx, Storage::load);
                                },
                                cx,
                            );
                            nav::push("manage-storage", view, cx);
                        })
                        .into_any_element(),
                    row("network-usage", "Network usage")
                        .subtitle(traffic)
                        .tile(Icon::Wifi)
                        .chevron()
                        .on_click(|_, _, cx| {
                            let view = network(cx);
                            nav::push("network-usage", view, cx);
                        })
                        .into_any_element(),
                ],
                INSET_TILE,
                l,
            )))
            .child(section_title("Calls and connection", l))
            .child(group(
                [
                    switch_row(
                        "low-data-calls",
                        "Use less data for calls",
                        "Calls use less data, at a slightly lower quality.",
                        Some(Icon::Phone),
                        s.low_data_calls,
                        |s, on| s.low_data_calls = on,
                    ),
                    row("storage-proxy", "Proxy")
                        .subtitle(proxy)
                        .tile(Icon::Globe)
                        .chevron()
                        .on_click(|_, window, cx| crate::you::open(Setting::Server, window, cx))
                        .into_any_element(),
                ],
                INSET_TILE,
                l,
            ))
            .child(section_title("Media auto-download", l))
            .child(auto_download(&s, l))
            .child(footnote(
                "This computer downloads by the Wi-Fi column; mobile data is for your phones. Media that isn't downloaded waits in the chat until you open it.",
                l,
            ))
            .child(section_title("Media upload quality", l))
            .child(div().px_4().flex().child(segmented(
                "upload-quality", "Media upload quality",
                &quality,
                usize::from(s.hd_uploads),
                l,
                |i, _, cx| change(cx, move |s| s.hd_uploads = i == 1),
            )))
            .child(footnote("HD photos and videos look sharper, but they're larger and take longer to send.", l));
        frame("storage", "Storage and data", Vec::new(), body, window, cx)
    }
}

/// A proxy link as a person reads it: its host, without a secret it may carry.
fn proxy_host(link: &str) -> String {
    let rest = link.split_once("://").map_or(link, |(_, rest)| rest);
    let rest = rest.split(['/', '?', '#']).next().unwrap_or(rest);
    rest.rsplit_once('@')
        .map_or(rest, |(_, host)| host)
        .to_owned()
}

/// One kind of media's two switches: on Wi-Fi, on mobile data.
struct Kind {
    title: &'static str,
    glyph: Icon,
    get: fn(&Settings) -> (bool, bool),
    set: fn(&mut Settings, (bool, bool)),
}

const KINDS: [Kind; 4] = [
    Kind {
        title: "Photos",
        glyph: Icon::Image,
        get: |s| s.auto_photos,
        set: |s, v| s.auto_photos = v,
    },
    Kind {
        title: "Audio",
        glyph: Icon::Mic,
        get: |s| s.auto_audio,
        set: |s, v| s.auto_audio = v,
    },
    Kind {
        title: "Videos",
        glyph: Icon::Video,
        get: |s| s.auto_video,
        set: |s, v| s.auto_video = v,
    },
    Kind {
        title: "Documents",
        glyph: Icon::File,
        get: |s| s.auto_docs,
        set: |s, v| s.auto_docs = v,
    },
];

/// The width of a column of switches.
const LANE: f32 = 96.;

/// A small table: one row per kind, a Wi-Fi and a mobile data column of switches.
fn auto_download(s: &Settings, l: Look) -> impl IntoElement {
    let lane = move |label: &'static str| {
        div().w(px(LANE)).flex().justify_center().child(
            text(label, dt::font::CAPTION, 16., l.p.muted_foreground)
                .font_weight(FontWeight::SEMIBOLD),
        )
    };
    let rows = KINDS.iter().enumerate().map(|(i, k)| {
        let (wifi, mobile) = (k.get)(s);
        let cell = |mobile_lane: bool, on: bool| {
            let (get, set) = (k.get, k.set);
            let (label, id) = if mobile_lane {
                (
                    format!("{} on mobile data", k.title),
                    format!("auto-{}-mobile", k.title.to_lowercase()),
                )
            } else {
                (
                    format!("{} on Wi-Fi", k.title),
                    format!("auto-{}-wifi", k.title.to_lowercase()),
                )
            };
            div().w(px(LANE)).flex().justify_center().child(toggle(
                SharedString::from(id),
                label,
                on,
                l,
                move |on, _, cx| {
                    change(cx, move |s| {
                        let (mut wifi, mut mobile) = get(s);
                        if mobile_lane {
                            mobile = on;
                        } else {
                            wifi = on;
                        }
                        set(s, (wifi, mobile));
                    });
                },
            ))
        };
        div()
            .when(i > 0, |el| el.border_t_1().border_color(c(l.p.border)))
            .min_h(px(l.m.row_h))
            .px_4()
            .py_2()
            .flex()
            .items_center()
            .gap_3()
            .child(icon_tile(k.glyph, l))
            .child(
                div()
                    .flex_1()
                    .child(text(k.title, dt::font::BODY_DESKTOP, 20., l.p.foreground)),
            )
            .child(cell(false, wifi))
            .child(cell(true, mobile))
    });
    div().px_4().child(
        card(l)
            .overflow_hidden()
            .child(
                // The headings sit over their columns: the same gaps as the rows.
                div()
                    .px_4()
                    .pt_3()
                    .pb_1()
                    .flex()
                    .items_center()
                    .gap_3()
                    .child(div().flex_1())
                    .child(lane("Wi-Fi"))
                    .child(lane("Mobile data")),
            )
            .children(rows),
    )
}

// ---------------------------------------------------------------------------------------
// Manage storage

/// The kinds in the bar, each with its hue: the brand violet, then avatar hues far from it
/// and from each other. A legend names each, so colour is never the only cue.
const BAR: [StoredKind; 4] = [
    StoredKind::Video,
    StoredKind::Photo,
    StoredKind::Document,
    StoredKind::Voice,
];

fn hue(kind: StoredKind, l: Look) -> dt::Rgba {
    let avatar = |n: u8| l.p.get(&format!("avatar-{n}")).unwrap_or(l.p.primary);
    match kind {
        StoredKind::Video => l.p.primary,
        StoredKind::Photo => avatar(8),
        StoredKind::Document => avatar(5),
        StoredKind::Voice => avatar(1),
    }
}

const fn plural(kind: StoredKind) -> &'static str {
    match kind {
        StoredKind::Photo => "Photos",
        StoredKind::Video => "Videos",
        StoredKind::Voice => "Voice messages",
        StoredKind::Document => "Documents",
    }
}

const fn one(kind: StoredKind) -> &'static str {
    match kind {
        StoredKind::Photo => "Photo",
        StoredKind::Video => "Video",
        StoredKind::Voice => "Voice message",
        StoredKind::Document => "Document",
    }
}

const fn glyph(kind: StoredKind) -> Icon {
    match kind {
        StoredKind::Photo => Icon::Image,
        StoredKind::Video => Icon::Video,
        StoredKind::Voice => Icon::Mic,
        StoredKind::Document => Icon::File,
    }
}

/// Each chat's total, largest first, locked chats left out (they're counted apart).
fn chat_totals(files: &[StoredFile]) -> Vec<([u8; 16], u64)> {
    let mut totals: Vec<([u8; 16], u64)> = Vec::new();
    for f in files.iter().filter(|f| !f.locked) {
        match totals.iter_mut().find(|(chat, _)| *chat == f.chat) {
            Some((_, bytes)) => *bytes += f.bytes,
            None => totals.push((f.chat, f.bytes)),
        }
    }
    totals.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.cmp(&b.0)));
    totals
}

/// What to do when files are deleted: the pages under it count again.
type Changed = Rc<dyn Fn(&mut App)>;

/// A spinner while the core answers.
fn waiting(l: Look, reduced: bool) -> gpui_kit::Div {
    column().child(
        div()
            .pt_6()
            .flex()
            .justify_center()
            .child(spinner(24., l, reduced)),
    )
}

/// Manage storage: the total, what it's made of, and chats by size.
struct Manage {
    files: Option<Vec<StoredFile>>,
    changed: Changed,
    _model: Subscription,
}

fn manage(changed: impl Fn(&mut App) + 'static, cx: &mut App) -> AnyView {
    cx.new(|cx| {
        let mut this = Manage {
            files: None,
            changed: Rc::new(changed),
            _model: cx.observe(&model(cx), |_, _, cx| cx.notify()),
        };
        this.load(cx);
        this
    })
    .into()
}

impl Manage {
    fn load(&mut self, cx: &mut Context<Self>) {
        run(
            cx,
            |core| async move { core.stored_files().await },
            |this, files: Result<Vec<StoredFile>, CoreError>, cx| {
                match files {
                    Ok(files) => this.files = Some(files),
                    Err(e) => {
                        this.files = Some(Vec::new());
                        toast::show(e.to_string(), cx);
                    }
                }
                cx.notify();
            },
        );
    }

    fn overview(&self, files: &[StoredFile], l: Look, cx: &mut Context<Self>) -> gpui_kit::Div {
        let total: u64 = files.iter().map(|f| f.bytes).sum();
        let by_kind: Vec<(StoredKind, u64)> = BAR
            .iter()
            .map(|&k| {
                (
                    k,
                    files.iter().filter(|f| f.kind == k).map(|f| f.bytes).sum(),
                )
            })
            .collect();
        let locked: u64 = files.iter().filter(|f| f.locked).map(|f| f.bytes).sum();
        let spoken = std::iter::once(format!("{} used by Songbird", size(total)))
            .chain(
                by_kind
                    .iter()
                    .map(|(k, b)| format!("{} {}", plural(*k), size(*b))),
            )
            .collect::<Vec<_>>()
            .join(", ");
        let summary = card(l)
            .id("storage-total")
            .spoken(SharedString::from(spoken))
            .p_4()
            .flex()
            .flex_col()
            .gap_3()
            .child(
                div()
                    .flex()
                    .items_end()
                    .gap_2()
                    .child(text(size(total), dt::font::DISPLAY, 34., l.p.foreground).font_weight(FontWeight::BOLD))
                    .child(div().pb_1().child(text("used by Songbird", dt::font::BODY_DESKTOP, 20., l.p.muted_foreground))),
            )
            .child(
                // Shares of the bar; a tiny share still shows as a sliver.
                div()
                    .h(px(10.))
                    .flex()
                    .gap(px(2.))
                    .rounded_full()
                    .overflow_hidden()
                    .bg(c(l.p.muted))
                    .children({
                        let shown: Vec<(StoredKind, u64)> = by_kind.iter().copied().filter(|(_, b)| *b > 0).collect();
                        let last = shown.len().saturating_sub(1);
                        shown.into_iter().enumerate().map(move |(i, (k, b))| {
                            #[allow(clippy::cast_precision_loss)]
                            let share = b as f32 / total.max(1) as f32;
                            // The ends are rounded here: the track doesn't clip its corners.
                            div()
                                .h_full()
                                .min_w(px(4.))
                                .flex_basis(gpui_kit::relative(share))
                                .when(i == 0, |el| el.rounded_l_full())
                                .when(i == last, |el| el.rounded_r_full())
                                .bg(c(hue(k, l)))
                        })
                    }),
            )
            .child(div().flex().flex_wrap().gap_x_4().gap_y(px(6.)).children(by_kind.iter().map(|&(k, b)| {
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child(div().size(px(10.)).rounded(px(3.)).bg(c(hue(k, l))))
                    .child(text(format!("{} {}", plural(k), size(b)), dt::font::SMALL, 18., l.p.muted_foreground))
            })))
            .child(text(
                "Deleting files frees space on this computer. The messages stay, but a deleted file can't be downloaded again: the server keeps a file only until everyone it was sent to has it.",
                dt::font::SMALL,
                18.,
                l.p.muted_foreground,
            ));
        let mut rows: Vec<AnyElement> = Vec::new();
        for (chat, bytes) in chat_totals(files) {
            let title = model(cx)
                .read(cx)
                .chat(chat)
                .map_or_else(|| "A chat you left".to_owned(), |c| c.title.clone());
            let changed = self.changed.clone();
            let me = cx.entity().downgrade();
            rows.push(
                row(account_id("storage-chat", &chat), title.clone())
                    .lead(avatar(chat, &title, 36., l, cx))
                    .value(size(bytes))
                    .on_click(move |_, _, cx| {
                        let changed = changed.clone();
                        let me = me.clone();
                        let view = chat_files(
                            chat,
                            title.clone(),
                            move |cx| {
                                changed(cx);
                                let _gone = me.update(cx, Manage::load);
                            },
                            cx,
                        );
                        nav::push(format!("chat-storage-{}", nav::hex(&chat)), view, cx);
                    })
                    .into_any_element(),
            );
        }
        if locked > 0 {
            // A locked chat's name stays out of this list.
            rows.push(
                row("storage-locked", "Locked chats")
                    .subtitle("Open them from Locked chats to manage their files.")
                    .lead(icon_tile(Icon::Lock, l))
                    .value(size(locked))
                    .into_any_element(),
            );
        }
        column()
            .child(div().px_4().pt_4().child(summary))
            .child(section_title("Chats, largest first", l))
            .child(group(rows, INSET_AVATAR, l))
    }
}

impl Render for Manage {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let reduced = !settings(cx).animations;
        let body = match self.files.clone() {
            None => waiting(l, reduced),
            Some(files) if files.is_empty() => column().child(empty_state(
                Icon::HardDrive,
                "Nothing stored",
                "Photos, videos and files you get will show here.",
                None,
                l,
            )),
            Some(files) => self.overview(&files, l, cx),
        };
        frame(
            "manage-storage",
            "Manage storage",
            Vec::new(),
            body,
            window,
            cx,
        )
    }
}

/// A kept file's key: its message's author and id and its place in the message.
type FileKey = ([u8; 16], [u8; 16], u32);

const fn key(f: &StoredFile) -> FileKey {
    (f.author, f.id, f.idx)
}

/// One chat's files, largest first, to choose and delete.
struct ChatFiles {
    chat: [u8; 16],
    title: String,
    files: Option<Vec<StoredFile>>,
    chosen: HashSet<FileKey>,
    changed: Changed,
}

fn chat_files(
    chat: [u8; 16],
    title: String,
    changed: impl Fn(&mut App) + 'static,
    cx: &mut App,
) -> AnyView {
    cx.new(|cx| {
        let mut this = ChatFiles {
            chat,
            title,
            files: None,
            chosen: HashSet::new(),
            changed: Rc::new(changed),
        };
        this.load(cx);
        this
    })
    .into()
}

impl ChatFiles {
    fn load(&mut self, cx: &mut Context<Self>) {
        let chat = self.chat;
        run(
            cx,
            |core| async move { core.stored_files().await },
            move |this, files: Result<Vec<StoredFile>, CoreError>, cx| {
                let files: Vec<StoredFile> = files
                    .unwrap_or_default()
                    .into_iter()
                    .filter(|f| f.chat == chat && !f.locked)
                    .collect();
                let there: HashSet<FileKey> = files.iter().map(key).collect();
                this.chosen.retain(|k| there.contains(k));
                this.files = Some(files);
                cx.notify();
            },
        );
    }

    fn chosen_files(&self) -> Vec<StoredFile> {
        self.files
            .iter()
            .flatten()
            .filter(|f| self.chosen.contains(&key(f)))
            .cloned()
            .collect()
    }

    fn all(&self) -> bool {
        self.files
            .as_ref()
            .is_some_and(|f| !f.is_empty() && self.chosen.len() == f.len())
    }

    fn flip(&mut self, k: FileKey, cx: &mut Context<Self>) {
        if !self.chosen.remove(&k) {
            self.chosen.insert(k);
        }
        cx.notify();
    }

    fn flip_all(&mut self, cx: &mut Context<Self>) {
        if self.all() {
            self.chosen.clear();
        } else {
            self.chosen = self.files.iter().flatten().map(key).collect();
        }
        cx.notify();
    }

    fn delete(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let chosen = self.chosen_files();
        let n = chosen.len();
        if n == 0 {
            return;
        }
        let bytes: u64 = chosen.iter().map(|f| f.bytes).sum();
        let doomed: Vec<FileKey> = chosen.iter().map(key).collect();
        let title = if n == 1 {
            "Delete 1 file?".to_owned()
        } else {
            format!("Delete {n} files?")
        };
        let detail = format!(
            "This frees {} on this computer. The messages stay in the chat, but these files can't be downloaded again.",
            size(bytes)
        );
        let me = cx.entity().downgrade();
        overlay::confirm(&title, &detail, "Delete", window, cx, move |_, cx| {
            let _gone = me.update(cx, |_, cx| {
                run(
                    cx,
                    move |core| async move { core.delete_stored_files(doomed).await },
                    |this, freed: Result<u64, CoreError>, cx| match freed {
                        Ok(freed) => {
                            this.chosen.clear();
                            toast::show(format!("Freed {}", size(freed)), cx);
                            (this.changed)(cx);
                            this.load(cx);
                        }
                        Err(e) => toast::show(e.to_string(), cx),
                    },
                );
            });
        });
    }

    fn list(&self, files: &[StoredFile], l: Look, cx: &mut Context<Self>) -> gpui_kit::Div {
        let count = files.len();
        let chosen = self.chosen_files();
        let n = chosen.len();
        let bytes: u64 = chosen.iter().map(|f| f.bytes).sum();
        let rows: Vec<AnyElement> = files
            .iter()
            .enumerate()
            .map(|(i, f)| {
                let k = key(f);
                let on = self.chosen.contains(&k);
                let when = crate::design::time::day_label(f.stored_ms);
                div()
                    .id(SharedString::from(format!(
                        "file-{}-{}-{}",
                        nav::hex(&f.author),
                        nav::hex(&f.id),
                        f.idx
                    )))
                    .role(Role::ListBoxOption)
                    .aria_label(SharedString::from(format!(
                        "{}, {}, {}",
                        f.name,
                        one(f.kind),
                        size(f.bytes)
                    )))
                    .aria_selected(on)
                    .aria_position_in_set(i + 1)
                    .aria_size_of_set(count)
                    .focusable()
                    .tab_stop(true)
                    .cursor_pointer()
                    .when(i > 0, |el| el.border_t_1().border_color(c(l.p.border)))
                    .min_h(px(52.))
                    .px_4()
                    .py_2()
                    .flex()
                    .items_center()
                    .gap_3()
                    .when(on, |el| el.bg(c(l.p.accent)))
                    .hover(move |s| s.bg(c(l.p.muted)))
                    .focus_visible(move |s| s.shadow(ring(l)))
                    .on_click(cx.listener(move |this, _, _, cx| this.flip(k, cx)))
                    .child(check_circle(on, l))
                    .child(
                        div()
                            .size(px(40.))
                            .flex_none()
                            .rounded(px(l.r.small))
                            .bg(c(l.p.accent))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(icon(glyph(f.kind), 18., l.p.primary)),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .flex()
                            .flex_col()
                            .gap(px(2.))
                            .child(
                                text(f.name.clone(), dt::font::BODY_DESKTOP, 20., l.p.foreground)
                                    .truncate(),
                            )
                            .child(text(
                                format!("{} · {when}", one(f.kind)),
                                dt::font::SMALL,
                                18.,
                                l.p.muted_foreground,
                            )),
                    )
                    .child(
                        text(size(f.bytes), dt::font::SMALL, 18., l.p.muted_foreground)
                            .whitespace_nowrap(),
                    )
                    .into_any_element()
            })
            .collect();
        let label = match n {
            0 => "Select files to delete".to_owned(),
            1 => format!("Delete 1 file · {}", size(bytes)),
            n => format!("Delete {n} files · {}", size(bytes)),
        };
        column()
            .child(
                div().px_4().pt_4().child(
                    card(l)
                        .id("chat-files")
                        .role(Role::ListBox)
                        .aria_label("Files")
                        .overflow_hidden()
                        .children(rows),
                ),
            )
            .child(
                div().px_4().pt_4().flex().child(
                    button("delete-files", label)
                        .danger()
                        .full()
                        .disabled(n == 0)
                        .on_click(cx.listener(|this, _, window, cx| this.delete(window, cx))),
                ),
            )
    }
}

impl Render for ChatFiles {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let reduced = !settings(cx).animations;
        let mut actions: Vec<AnyElement> = Vec::new();
        if self.files.as_ref().is_some_and(|f| !f.is_empty()) {
            actions.push(
                button(
                    "select-all",
                    if self.all() {
                        "Deselect all"
                    } else {
                        "Select all"
                    },
                )
                .ghost()
                .small()
                .on_click(cx.listener(|this, _, _, cx| this.flip_all(cx)))
                .into_any_element(),
            );
        }
        let body = match self.files.clone() {
            None => waiting(l, reduced),
            Some(files) if files.is_empty() => column().child(empty_state(
                Icon::HardDrive,
                "Nothing stored",
                "This chat has no files on this computer.",
                None,
                l,
            )),
            Some(files) => self.list(&files, l, cx),
        };
        frame(
            SharedString::from(format!("chat-storage-{}", nav::hex(&self.chat))),
            self.title.clone(),
            actions,
            body,
            window,
            cx,
        )
    }
}

/// A round mark: empty, or filled with a check when chosen.
fn check_circle(on: bool, l: Look) -> impl IntoElement {
    div()
        .size(px(22.))
        .flex_none()
        .rounded_full()
        .border_2()
        .border_color(c(if on { l.p.primary } else { l.p.input }))
        .when(on, |el| el.bg(c(l.p.primary)))
        .flex()
        .items_center()
        .justify_center()
        .when(on, |el| {
            el.child(icon(Icon::Check, 13., l.p.primary_foreground))
        })
}

// ---------------------------------------------------------------------------------------
// Network usage

/// Network usage since the last reset, counted on this computer only.
struct Network {
    usage: Option<NetworkUsage>,
}

fn network(cx: &mut App) -> AnyView {
    cx.new(|cx| {
        let mut this = Network { usage: None };
        this.load(cx);
        this
    })
    .into()
}

impl Network {
    fn load(&mut self, cx: &mut Context<Self>) {
        run(
            cx,
            |core| async move { core.network_usage().await },
            |this, usage: Result<NetworkUsage, CoreError>, cx| {
                match usage {
                    Ok(u) => this.usage = Some(u),
                    Err(e) => toast::show(e.to_string(), cx),
                }
                cx.notify();
            },
        );
    }

    fn reset(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let me = cx.entity().downgrade();
        overlay::confirm(
            "Reset network usage?",
            "The counts start again from zero. Nothing else changes.",
            "Reset",
            window,
            cx,
            move |_, cx| {
                let _gone = me.update(cx, |_, cx| {
                    run(
                        cx,
                        |core| async move { core.reset_network_usage().await },
                        |this, answer: Result<(), CoreError>, cx| match answer {
                            Ok(()) => this.load(cx),
                            Err(e) => toast::show(e.to_string(), cx),
                        },
                    );
                });
            },
        );
    }
}

/// The date counting began, as a person says it: "7 December 2026".
fn since(ms: u64) -> String {
    let at = i64::try_from(ms)
        .ok()
        .and_then(chrono::DateTime::from_timestamp_millis);
    at.map_or_else(String::new, |at| {
        at.with_timezone(&chrono::Local)
            .format("%-d %B %Y")
            .to_string()
    })
}

impl Render for Network {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let reduced = !settings(cx).animations;
        let body = match self.usage {
            None => waiting(l, reduced),
            Some(u) => {
                let line =
                    |id: &'static str, title: &'static str, glyph: Icon, sent: u64, got: u64| {
                        row(id, title)
                            .tile(glyph)
                            .subtitle(format!("Sent {} · Received {}", size(sent), size(got)))
                            .into_any_element()
                    };
                let headline = format!(
                    "{} sent and received since {}",
                    size(total(&u)),
                    since(u.since_ms)
                );
                column()
                    .child(
                        div().px_4().pt_4().child(
                            card(l)
                                .id("usage-total")
                                .spoken(SharedString::from(headline))
                                .p_4()
                                .flex()
                                .flex_col()
                                .gap_1()
                                .child(
                                    text(size(total(&u)), dt::font::DISPLAY, 34., l.p.foreground)
                                        .font_weight(FontWeight::BOLD),
                                )
                                .child(text(
                                    format!("Sent and received since {}", since(u.since_ms)),
                                    dt::font::SMALL,
                                    18.,
                                    l.p.muted_foreground,
                                )),
                        ),
                    )
                    .child(div().pt_4().child(group(
                        [
                            line(
                                "usage-messages",
                                "Messages",
                                Icon::Chats,
                                u.messages_sent,
                                u.messages_received,
                            ),
                            line(
                                "usage-media",
                                "Media",
                                Icon::Image,
                                u.media_sent,
                                u.media_received,
                            ),
                            line(
                                "usage-calls",
                                "Calls",
                                Icon::Phone,
                                u.calls_sent,
                                u.calls_received,
                            ),
                        ],
                        INSET_TILE,
                        l,
                    )))
                    .child(
                        div().px_4().pt_4().flex().child(
                            button("reset-usage", "Reset statistics")
                                .outline()
                                .on_click(
                                    cx.listener(|this, _, window, cx| this.reset(window, cx)),
                                ),
                        ),
                    )
                    .child(footnote(
                        "Counted on this computer only. Songbird doesn't collect usage statistics.",
                        l,
                    ))
            }
        };
        frame(
            "network-usage",
            "Network usage",
            Vec::new(),
            body,
            window,
            cx,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_proxy_shows_its_host_and_not_its_secret() {
        assert_eq!(
            proxy_host("https://user:secret@proxy.example.org:443/path?x=1"),
            "proxy.example.org:443"
        );
        assert_eq!(proxy_host("socks5://10.0.0.1:1080"), "10.0.0.1:1080");
    }
}
