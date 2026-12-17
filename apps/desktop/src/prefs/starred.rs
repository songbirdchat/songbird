//! Starred messages (SET-19): every star this account keeps, by chat, the chat with the newest
//! star first. The stars are synced records (`set_starred`); a row opens its message in the
//! chat (`chat::reveal`), and Unstar takes the star away on every device.

use std::collections::HashMap;

use gpui_kit::{AnyElement, AnyView, App, Context, SharedString, Subscription, Window, prelude::*};
use songbird_session::{CoreError, Known, MessageBody, MessageItem, preview};

use super::parts::column;
use crate::chat;
use crate::core::model::{core, model, run};
use crate::design::time::when_label;
use crate::design::{
    INSET_PLAIN, Icon, empty_state, footnote, group, icon_btn, look, row, section_title, toast,
};
use crate::shell::nav;
use crate::shell::page::page as frame;

pub(super) fn page(cx: &mut App) -> AnyView {
    cx.new(|cx| {
        let mut this = Starred {
            stars: Vec::new(),
            loaded: false,
            loading: false,
            names: HashMap::new(),
            // A star set or taken away on another device arrives as a change to the chats.
            _model: cx.observe(&model(cx), |this: &mut Starred, _, cx| this.load(cx)),
        };
        this.load(cx);
        this
    })
    .into()
}

struct Starred {
    stars: Vec<MessageItem>,
    loaded: bool,
    loading: bool,
    /// What each author in a group is called, asked once.
    names: HashMap<[u8; 16], String>,
    _model: Subscription,
}

/// A star's line: its text, else what it is.
fn line(m: &MessageItem) -> String {
    match &m.body {
        MessageBody::Text { text, .. } if text.trim().is_empty() => "Message".to_owned(),
        MessageBody::Text { text, .. } => text.split_whitespace().collect::<Vec<_>>().join(" "),
        body => preview(body),
    }
}

/// The stars by chat: the chat with the newest star first, each chat's newest first (the
/// core gives them newest first).
fn by_chat(stars: &[MessageItem]) -> Vec<([u8; 16], Vec<&MessageItem>)> {
    let mut out: Vec<([u8; 16], Vec<&MessageItem>)> = Vec::new();
    for m in stars {
        match out.iter_mut().find(|(chat, _)| *chat == m.chat) {
            Some((_, list)) => list.push(m),
            None => out.push((m.chat, vec![m])),
        }
    }
    out
}

impl Starred {
    fn load(&mut self, cx: &mut Context<Self>) {
        if self.loading {
            return;
        }
        self.loading = true;
        run(
            cx,
            |core| async move { core.starred().await },
            |this, answer: Result<Vec<MessageItem>, CoreError>, cx| {
                this.loading = false;
                match answer {
                    Ok(stars) => {
                        for m in &stars {
                            this.ask_name(m.author, m.chat, m.mine, cx);
                        }
                        if !this.loaded || stars != this.stars {
                            this.stars = stars;
                            this.loaded = true;
                            cx.notify();
                        }
                    }
                    Err(e) => {
                        this.loaded = true;
                        toast::show(e.to_string(), cx);
                        cx.notify();
                    }
                }
            },
        );
    }

    /// Asks the core once what a group's author is called; a direct chat's other person is
    /// the chat's title.
    fn ask_name(&mut self, author: [u8; 16], chat: [u8; 16], mine: bool, cx: &mut Context<Self>) {
        if mine || author == chat || self.names.contains_key(&author) {
            return;
        }
        self.names.insert(author, String::new());
        run(
            cx,
            move |core| async move { core.known(author).await },
            move |this, known: Result<Known, CoreError>, cx| {
                if let Ok(known) = known {
                    let name = if known.name.is_empty() {
                        known.username
                    } else {
                        known.name
                    };
                    this.names.insert(author, name);
                    cx.notify();
                }
            },
        );
    }

    fn author(&self, m: &MessageItem, cx: &App) -> String {
        if m.mine {
            return "You".to_owned();
        }
        if let Some(name) = self.names.get(&m.author).filter(|n| !n.is_empty()) {
            return name.clone();
        }
        model(cx)
            .read(cx)
            .chat(m.author)
            .map_or_else(|| "Someone".to_owned(), |c| c.title.clone())
    }

    fn unstar(&mut self, m: MessageItem, cx: &mut Context<Self>) {
        match core(cx).set_starred(m.chat, m.author, m.id, false) {
            Ok(()) => {
                self.stars
                    .retain(|s| !(s.id == m.id && s.author == m.author));
                toast::show("Unstarred", cx);
            }
            Err(e) => toast::show(e.to_string(), cx),
        }
        cx.notify();
    }
}

impl Render for Starred {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let mut body = column();
        if self.loaded && self.stars.is_empty() {
            body = body.child(empty_state(
                Icon::Star,
                "No starred messages",
                "Open a message's menu and choose Star to keep it here.",
                None,
                l,
            ));
        }
        let groups: Vec<([u8; 16], Vec<MessageItem>)> = by_chat(&self.stars)
            .into_iter()
            .map(|(chat, list)| (chat, list.into_iter().cloned().collect()))
            .collect();
        for (chat, list) in groups {
            let title = model(cx)
                .read(cx)
                .chat(chat)
                .map_or_else(|| "Chat".to_owned(), |c| c.title.clone());
            let rows: Vec<AnyElement> = list
                .into_iter()
                .map(|m| {
                    let key = format!("star-{}-{}", nav::hex(&m.author), nav::hex(&m.id));
                    let text = line(&m);
                    let sub = format!("{} \u{00B7} {}", self.author(&m, cx), when_label(m.sent_ms));
                    let (open, gone) = (m.clone(), m.clone());
                    row(SharedString::from(key.clone()), text)
                        .subtitle(sub)
                        .trailing(
                            icon_btn(
                                SharedString::from(format!("{key}-unstar")),
                                Icon::Star,
                                "Unstar",
                            )
                            .ink(l.p.primary)
                            .on_click(
                                cx.listener(move |this, _, _, cx| this.unstar(gone.clone(), cx)),
                            ),
                        )
                        .on_click(move |_, window, cx| {
                            chat::reveal(open.chat, open.author, open.id, window, cx)
                        })
                        .into_any_element()
                })
                .collect();
            body = body
                .child(section_title(title, l))
                .child(group(rows, INSET_PLAIN, l));
        }
        if !self.stars.is_empty() {
            body = body.child(footnote(
                "Stars are encrypted and sync to your devices. Choose one to open it in its chat; the star at the end takes it away.",
                l,
            ));
        }
        frame("starred", "Starred messages", Vec::new(), body, window, cx)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn star(chat: u8, id: u8, sent_ms: u64) -> MessageItem {
        MessageItem {
            chat: [chat; 16],
            author: [chat; 16],
            id: [id; 16],
            mine: false,
            sent_ms,
            stored_ms: sent_ms,
            status: songbird_session::Status::Delivered,
            body: MessageBody::Text {
                pack: None,
                text: format!("m{id}"),
                link: None,
                pictures: Vec::new(),
            },
            reply_to: None,
            reactions: Vec::new(),
            reacted: Vec::new(),
            starred: true,
            pinned: false,
            forwarded: false,
            downloaded: true,
            removed: false,
            edited: false,
            album: None,
            files: 0,
        }
    }

    #[test]
    fn stars_are_grouped_by_chat_newest_chat_first() {
        // The core hands them newest first.
        let stars = [
            star(2, 5, 50),
            star(1, 4, 40),
            star(2, 3, 30),
            star(1, 2, 20),
        ];
        let groups = by_chat(&stars);
        assert_eq!(groups.len(), 2);
        assert_eq!(groups[0].0, [2; 16]);
        assert_eq!(
            groups[0].1.iter().map(|m| m.id[0]).collect::<Vec<_>>(),
            [5, 3]
        );
        assert_eq!(
            groups[1].1.iter().map(|m| m.id[0]).collect::<Vec<_>>(),
            [4, 2]
        );
    }

    #[test]
    fn a_star_reads_as_one_line() {
        let mut m = star(1, 1, 1);
        m.body = MessageBody::Text {
            pack: None,
            text: "two\nlines  here".to_owned(),
            link: None,
            pictures: Vec::new(),
        };
        assert_eq!(line(&m), "two lines here");
        m.body = MessageBody::Text {
            pack: None,
            text: "  ".to_owned(),
            link: None,
            pictures: Vec::new(),
        };
        assert_eq!(line(&m), "Message");
    }
}
