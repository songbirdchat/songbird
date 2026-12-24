//! What a message carries besides text: photos, videos, files, voice messages, stickers and
//! GIFs, places, polls, events, contacts and link cards; the attach menu, the recorder, the
//! pickers and the media viewer.

use std::path::PathBuf;

use gpui_kit::{AnyElement, App, Window};
use songbird_session::MessageItem;

/// The body of a message that isn't plain text, as its bubble shows it; `None` for a text
/// message (the conversation draws those itself). `around` is the conversation's messages, where
/// an album's other items are found (the window's own: a pop-out's, or an older page).
pub fn body(
    chat: [u8; 16],
    message: &MessageItem,
    around: &[MessageItem],
    window: &mut Window,
    cx: &mut App,
) -> Option<AnyElement> {
    bubbles::body(chat, message, around, window, cx)
}

/// The messages `message` stands for: an album's every item (in album order) when it is an
/// album's first, else itself. Menus and selections act on all of them, as the phones do.
pub fn members(message: &MessageItem, around: &[MessageItem]) -> Vec<MessageItem> {
    bubbles::members(message, around)
}

/// Opens the attach menu for `chat` at the composer's attach button.
pub fn attach_menu(
    chat: impl Into<songbird_session::SendTarget>,
    at: gpui_kit::Point<gpui_kit::Pixels>,
    window: &mut Window,
    cx: &mut App,
) {
    attach::menu(chat.into(), at, window, cx);
}

/// Sends files dropped on or pasted into `chat`: only images go as photos.
pub fn send_files(
    chat: impl Into<songbird_session::SendTarget>,
    paths: Vec<PathBuf>,
    window: &mut Window,
    cx: &mut App,
) {
    attach::send_files(chat.into(), paths, window, cx);
}

/// Writes images pasted into the composer to files the send sheet reads.
pub fn write_pasted(images: &[(&'static str, &[u8])]) -> Vec<std::path::PathBuf> {
    files::write_pasted(images)
}

/// Opens the sticker and GIF picker for `chat` at the composer's Stickers button, on its
/// Stickers tab.
pub fn picker(
    chat: impl Into<songbird_session::SendTarget>,
    at: gpui_kit::Point<gpui_kit::Pixels>,
    window: &mut Window,
    cx: &mut App,
) {
    picker::open(chat.into(), picker::Tab::Stickers, at, window, cx);
}

/// The emoji picker for `chat`'s composer, on every system; on macOS it links to
/// the Character Viewer.
pub fn emoji_sheet(chat: [u8; 16], window: &mut Window, cx: &mut App) {
    emoji::open(emoji::Purpose::Insert { chat }, window, cx);
}

/// The emoji picker in reaction mode, a popover by the pointer, for message (`author`, `id`)
/// of `chat`, with this device's emoticons after Frequently used; `mine` is this
/// account's reaction, which picking again takes back.
pub fn reaction_picker(
    chat: [u8; 16],
    target: ([u8; 16], [u8; 16]),
    mine: Option<songbird_session::ReactionItem>,
    window: &mut Window,
    cx: &mut App,
) {
    let (author, id) = target;
    emoji::open(
        emoji::Purpose::React {
            chat,
            author,
            id,
            mine,
        },
        window,
        cx,
    );
}

/// Reacts to message `target` of `chat` with `emoji`, or takes this account's reaction back
/// when it is `mine` (one reaction per person); remembered for the reaction bar.
pub fn react(
    chat: [u8; 16],
    target: ([u8; 16], [u8; 16]),
    emoji: &str,
    mine: Option<&str>,
    cx: &mut App,
) {
    emoji::react(chat, target, emoji, mine, cx);
}

/// The emoji this device used most, best first (the core counts reactions and sent texts);
/// the reaction bar takes its extra choices from it.
pub fn frequent_emoji(cx: &mut App) -> Vec<String> {
    emoji_prefs::state(cx).frequent.clone()
}

/// Asks the core again for the emoji used most and the skin tone (a message was hovered).
pub fn refresh_emoji(cx: &mut App) {
    emoji_prefs::refresh(cx);
}

/// Whether typed emoticons become emoji (Preferences → Chats, on this computer).
pub fn replaces_text_with_emoji(cx: &mut App) -> bool {
    emoji_prefs::prefs(cx).replace_text
}

/// Turns "Replace text with emoji" on or off, on this computer.
pub fn set_replace_text_with_emoji(on: ReplaceText, cx: &mut App) {
    emoji_prefs::set_replace_text(on, cx);
}

/// Whether typed emoticons become emoji.
pub use emoji_prefs::ReplaceText;

/// The emoji matching `query` for the composer's suggestions, best first, in this device's
/// skin tone: each as (emoji, name).
pub fn emoji_found(query: &str, most: usize, cx: &mut App) -> Vec<(String, String)> {
    let tone = emoji_prefs::state(cx).tone;
    emoji_prefs::search(query, most)
        .into_iter()
        .map(|e| {
            let shown = if e.tones {
                songbird_session::emoji::catalogue::with_tone(e.emoji, tone)
            } else {
                e.emoji.to_owned()
            };
            (shown, e.name)
        })
        .collect()
}

/// An emoji's name in the system's language, capitalised ("Thumbs up"); `None` for what
/// isn't one emoji.
pub fn emoji_name(emoji: &str) -> Option<String> {
    let name = &emoji_prefs::entry_of(emoji)?.name;
    let mut chars = name.chars();
    let first = chars.next()?;
    Some(first.to_uppercase().chain(chars).collect())
}

/// An emoticon reaction's picture, `side` points square, by its hash; `None` while it
/// comes or when it couldn't (the chip shows the shortcode then).
pub fn reaction_picture(sha: [u8; 32], side: f32, cx: &mut App) -> Option<AnyElement> {
    let art = stickers::shelf::shelf(cx).update(cx, |s, cx| s.reaction_art(sha, cx))?;
    let drawn = stickers::art::sticker(
        Some(art).into(),
        "",
        side,
        stickers::art::Voice::Silent,
        songbird_design_tokens::Rgba(0),
        cx,
    );
    use gpui_kit::prelude::*;
    Some(
        gpui_kit::div()
            .size(gpui_kit::px(side))
            .child(drawn)
            .into_any_element(),
    )
}

/// An installed emoticon's artwork, filling the box it is put in (the composer's suggestions).
pub fn emoticon_art(pack: [u8; 16], object: u32, cx: &mut App) -> gpui_kit::AnyElement {
    let art = stickers::shelf::shelf(cx).update(cx, |s, cx| s.pack_art(pack, object, cx));
    stickers::art::sticker(
        art.into(),
        "",
        26.,
        stickers::art::Voice::Silent,
        songbird_design_tokens::Rgba(0),
        cx,
    )
}

/// The chat scene of pack `pack`, faint, filling the conversation behind its messages; `None`
/// until its artwork is ready.
pub fn chat_scene(pack: [u8; 16], cx: &mut App) -> Option<gpui_kit::AnyElement> {
    stickers::scene_backdrop(pack, cx)
}

/// A message that is exactly one emoji Google animates, drawn animated: it plays
/// once when new (sent at `sent_ms`) and on a click. `None` for any other text.
pub fn animated_emoji(
    text: &str,
    message: [u8; 16],
    sent_ms: u64,
    ink: songbird_design_tokens::Rgba,
    window: &mut Window,
    cx: &mut App,
) -> Option<gpui_kit::AnyElement> {
    (songbird_session::emoji::only_emoji(text) == Some(1) && emoji_motion::animates(text))
        .then(|| emoji_motion::single(text, message, sent_ms, ink, window, cx))
}

/// The emoji in `text`, each whole.
#[must_use]
pub fn emoji_in(text: &str) -> Vec<String> {
    stickers::emoji_in(text)
}

/// Whether `url` is a sticker pack's link, which opens its sheet.
#[must_use]
pub fn is_pack_link(url: &str) -> bool {
    stickers::is_pack_link(url)
}

/// Opens the sheet of the sticker pack `link` names.
pub fn open_pack_link(link: &str, window: &mut Window, cx: &mut App) {
    stickers::open_link(link, window, cx);
}

/// Opens My stickers: the added packs and the packs being made.
pub fn my_stickers(window: &mut Window, cx: &mut App) {
    stickers::my_stickers(window, cx);
}

/// Stops a sticker's sound (a call started).
pub fn stop_sticker_sound(cx: &mut App) {
    stickers::hear::stop(cx);
}

/// Pressing a sticker in a chat: an older sticker that names its pack opens the pack's sheet;
/// one of no pack shows large, with Add to Favorites; a built-in one (an emoji) does nothing.
pub fn open_sticker(message: &MessageItem, window: &mut Window, cx: &mut App) {
    bubbles::open_sticker(message, window, cx);
}

/// The menu of Add to my pack… for the sticker of message (author, id), at `at`.
pub fn add_sticker_to_pack_menu(
    author: [u8; 16],
    id: [u8; 16],
    at: gpui_kit::Point<gpui_kit::Pixels>,
    window: &mut Window,
    cx: &mut App,
) {
    stickers::add_message_menu(author, id, at, window, cx);
}

/// Opens the sheet of the pack an older sticker message names.
pub fn open_pack_of_message(author: [u8; 16], id: [u8; 16], window: &mut Window, cx: &mut App) {
    stickers::sheet::open(stickers::sheet::Source::Message { author, id }, window, cx);
}

/// The voice recorder's bar, which takes the composer's place while it records; `None` when
/// nothing is being recorded for `chat`.
pub fn recorder(
    chat: impl Into<songbird_session::SendTarget>,
    window: &mut Window,
    cx: &mut App,
) -> Option<AnyElement> {
    voice::bar(chat.into(), window, cx)
}

/// Starts recording a voice message for `chat`.
pub fn record(chat: impl Into<songbird_session::SendTarget>, window: &mut Window, cx: &mut App) {
    voice::start_recording(chat.into(), window, cx);
}

/// A message's picture, video or file as a square tile `side` points wide, for grids of
/// shared media. It is drawn only: whoever holds it makes it pressable (with [`open_media`]).
pub fn tile(
    chat: [u8; 16],
    message: &MessageItem,
    side: f32,
    window: &mut Window,
    cx: &mut App,
) -> AnyElement {
    bubbles::tile(chat, message, side, window, cx)
}

/// Opens a message's picture or video in the media viewer, or its file with the system.
pub fn open_media(chat: [u8; 16], message: &MessageItem, window: &mut Window, cx: &mut App) {
    bubbles::open_media(chat, message, window, cx);
}

/// Whether `message` is drawn inside another message's bubble (an album of four or more is one
/// grid at its first item), so the conversation leaves its row out. (Added for the albums.)
pub fn hidden(message: &MessageItem) -> bool {
    bubbles::hidden(message)
}

/// What Reply in the media viewer does: the conversation puts `message` in its reply bar.
/// The viewer offers Reply only once the conversation has given this. (Added for.)
pub fn on_reply(reply: impl Fn(&MessageItem, &mut Window, &mut App) + 'static, cx: &mut App) {
    store::store(cx).update(cx, |s, _| s.reply = Some(std::rc::Rc::new(reply)));
}

/// What picking an emoticon in the tray does: the conversation with the tray's chat puts it in
/// its composer. (.)
pub fn on_insert_emoticon(
    insert: impl Fn([u8; 16], songbird_session::Emoticon, &mut Window, &mut App) + 'static,
    cx: &mut App,
) {
    store::store(cx).update(cx, |s, _| {
        s.insert_emoticon = Some(std::rc::Rc::new(insert))
    });
}

/// What picking an emoji in the emoji sheet does: the conversation with the sheet's chat puts
/// `emoji` in its composer. (Added for.)
pub fn on_insert(insert: impl Fn([u8; 16], &str, &mut Window, &mut App) + 'static, cx: &mut App) {
    store::store(cx).update(cx, |s, _| s.insert = Some(std::rc::Rc::new(insert)));
}

/// How often a live location on screen is drawn again.
pub use live::REFRESH as LIVE_REFRESH;

mod attach;
mod bubbles;
mod cards;
mod compose;
mod emoji;
mod emoji_motion;
mod emoji_prefs;
mod files;
pub(crate) use files::save_as;
mod here;
mod live;
mod locate;
mod lottie;
mod map;
mod picker;
mod request;
pub(crate) mod sound;
mod stickers;
mod store;
mod text;
pub(crate) mod video;
pub(crate) mod video_editor;
mod viewer;
mod voice;

/// Dismissing a story must release its microphone, leaving chat recordings alone.
pub(crate) fn cancel_story_recording(author: [u8; 16], id: [u8; 16], cx: &mut App) {
    voice::cancel_for(songbird_session::SendTarget::Story { author, id }, cx);
}
