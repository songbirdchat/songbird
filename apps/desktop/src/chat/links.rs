//! Links in messages (MSG-2): a Songbird link opens in the app (a call link joins its call
//! after asking, a group link asks to join, a username link opens the chat, a sticker pack link
//! opens its sheet, D-0328); any other opens in the browser.

use gpui_kit::{App, Window};
use songbird_session::{CoreError, Found};

use crate::core::model::send;
use crate::design::{overlay, toast};
use crate::shell::nav;

const CALL: &str = "https://songbird.chat/call#";
const GROUP: &str = "https://songbird.chat/g#";
const USER: &str = "https://songbird.chat/u#";

/// Opens `url`.
pub(super) fn open(url: &str, window: &mut Window, cx: &mut App) {
    let url = url.trim().to_owned();
    if crate::rich::is_pack_link(&url) {
        crate::rich::open_pack_link(&url, window, cx);
    } else if url.starts_with(CALL) {
        crate::calls::open_link(&url, window, cx);
    } else if url.starts_with(GROUP) {
        overlay::ask_first(
            "Join this group?",
            "You'll see its messages from now on, and its members will see that you joined.",
            "Join",
            window,
            cx,
            move |_, cx| find(url, cx),
        );
    } else if url.starts_with(USER) {
        find(url, cx);
    } else {
        cx.open_url(&url);
    }
}

/// Asks the core who or what a Songbird link names, and opens its chat.
fn find(url: String, cx: &mut App) {
    send(
        cx,
        move |core| async move { core.find(url).await },
        |found: Result<Found, CoreError>, cx| match found {
            Ok(Found::Account { account, .. }) => nav::open_chat(account, cx),
            Ok(Found::Group { group }) => nav::open_chat(group, cx),
            Ok(Found::WaitingForApproval) => toast::show("Waiting for an admin to let you in.", cx),
            Err(CoreError::Refused(why)) => toast::show(why, cx),
            Err(e) => {
                log::warn!("opening a Songbird link failed: {e}");
                toast::show("Couldn't open that link", cx);
            }
        },
    );
}
