//! What Songbird can see (SET-11): the privacy centre. What the servers know and what they
//! never see, the article with the details, and five topics, each with more to read and, where
//! there is something to change, the way to it.

use gpui_kit::{
    AnyElement, AnyView, App, Context, FontWeight, Role, SharedString, Window, div, prelude::*,
};
use songbird_design_tokens as dt;
use songbird_session::help_article;

use super::Setting;
use super::parts::point;
use crate::core::platform::vault_unprotected;
use crate::design::overlay;
use crate::design::{
    INSET_PLAIN, Icon, body, button, card, footnote, group, hero_icon, icon_tile, look, muted,
    section_title, small, text,
};
use crate::shell::page::page;

/// What the servers can see.
const SEES: [&str; 10] = [
    "Your account ID and username, so people can find you.",
    "Your linked devices and their public keys.",
    "When your devices connect, and from which IP address.",
    "The size and timing of messages waiting for your devices.",
    "Which groups your devices are in, and who runs them.",
    "Who is in a call with whom, only while it rings or lasts.",
    "How many settings records you have, and when they change.",
    "Which devices a presence update goes to, and when.",
    "That a nudge happened between two accounts.",
    "For a supervised child: a key, the rules we enforce and an end date.",
];

/// What they never see.
const NEVER: [&str; 10] = [
    "Your messages.",
    "Your photos, videos and files.",
    "Your voice and video calls.",
    "Your name, photo and about.",
    "Group names, photos and descriptions.",
    "Your contacts.",
    "Your settings.",
    "Whether you're online, and your last seen.",
    "Your status and its emoji.",
    "What's in your backups.",
];

/// Where a topic's button leads.
#[derive(Clone, Copy)]
enum Action {
    Backups,
    Notifications,
}

/// A topic: its glyph, its title, what it says, what "Learn more" adds, and its button.
struct Topic {
    glyph: Icon,
    title: &'static str,
    says: &'static str,
    more: &'static str,
    action: Option<(&'static str, Action)>,
}

/// The words about this computer's own backups: what protects the files depends on where the
/// vault's key is kept.
fn computer_backups() -> (&'static str, &'static str) {
    if vault_unprotected() {
        (
            "Songbird keeps your chats on this computer encrypted, but this computer has no keyring to guard the key, so the key is kept beside them.",
            "A copy of this computer's files, like one in a system backup, holds both. Protect that backup as you protect the computer, and use Songbird's encrypted backup for your chats: it keeps them under a key only you hold.",
        )
    } else {
        (
            "Songbird keeps your chats on this computer encrypted, under a key in the system's secure store. A copy of the files alone can't be read.",
            "A backup of this computer, like Time Machine's, copies the locked files. Use Songbird's encrypted backup to move or restore your chats: it keeps them under a key only you hold.",
        )
    }
}

fn topics() -> [Topic; 5] {
    let (backups_say, backups_more) = computer_backups();
    [
        Topic {
            glyph: Icon::Cloud,
            title: "How your backups are protected",
            says: "Backups are locked on your device with a recovery key only you have. Songbird stores the locked copy and can't open it.",
            more: "Lose the recovery key and nobody can restore the backup, us included. Anyone who has it can restore your chats and, without a PIN, take over your account. Keep it somewhere safe, like a password manager.",
            action: Some(("Backup settings", Action::Backups)),
        },
        Topic {
            glyph: Icon::HardDrive,
            title: "Your computer's own backups",
            says: backups_say,
            more: backups_more,
            action: None,
        },
        Topic {
            glyph: Icon::Bell,
            title: "Notifications",
            says: "On this computer, Songbird makes its notifications itself, from messages it has already opened here. No push service is involved.",
            more: "On a phone, Apple or Google only learn that something arrived. The wake-up they deliver carries no name, no text and no chat: the phone fetches the locked message from Songbird and opens it itself.",
            action: Some(("Notification settings", Action::Notifications)),
        },
        Topic {
            glyph: Icon::Ban,
            title: "No ads, no trackers, no analytics",
            says: "Songbird has no advertising, no tracking code and no usage analytics.",
            more: "We're paid by subscriptions, not by your attention.",
            action: None,
        },
        Topic {
            glyph: Icon::Globe,
            title: "Where your data lives",
            says: "On servers in the European Union, under European privacy law (GDPR).",
            more: "Our servers and their backups are in Germany and Finland. The little our servers hold is listed above.",
            action: None,
        },
    ]
}

/// The privacy centre.
struct Centre {
    /// Which topics show their "Learn more".
    open: [bool; 5],
}

/// The privacy centre, new.
pub fn build(_window: &mut Window, cx: &mut App) -> AnyView {
    cx.new(|_| Centre { open: [false; 5] }).into()
}

/// The article with the details, in a sheet.
struct Details;

impl Render for Details {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let paragraphs = help_article("can-see").map_or(&[][..], |article| article.body);
        div()
            .p_4()
            .flex()
            .flex_col()
            .gap_3()
            .children(paragraphs.iter().map(|paragraph| body(*paragraph, l)))
    }
}

fn details(window: &mut Window, cx: &mut App) {
    let view = cx.new(|_| Details);
    overlay::sheet_wide("What Songbird can see", view.into(), 520., window, cx);
}

impl Centre {
    fn topic(
        &self,
        index: usize,
        topic: &Topic,
        cx: &mut Context<Self>,
        l: crate::design::Look,
    ) -> AnyElement {
        let open = self.open[index];
        let mut plate = card(l).mx_4().flex().flex_col().gap_3().child(
            div()
                .flex()
                .items_start()
                .gap_3()
                .child(icon_tile(topic.glyph, l))
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(
                            div()
                                .id(SharedString::from(format!("topic-{index}")))
                                .role(Role::Heading)
                                .aria_level(3)
                                .aria_label(topic.title)
                                .child(
                                    text(topic.title, dt::font::BODY_DESKTOP, 20., l.p.foreground)
                                        .font_weight(FontWeight::SEMIBOLD),
                                ),
                        )
                        .child(small(topic.says, l)),
                ),
        );
        if open {
            plate = plate.child(small(topic.more, l));
        }
        let mut buttons = div().flex().flex_wrap().gap_2().child(
            button(
                ("topic-more", index),
                if open { "Show less" } else { "Learn more" },
            )
            .ghost()
            .small()
            .icon(if open {
                Icon::ChevronUp
            } else {
                Icon::ChevronDown
            })
            .spoken(format!(
                "{}, {}",
                if open { "Show less" } else { "Learn more" },
                topic.title
            ))
            .on_click(cx.listener(move |this, _, _, cx| {
                this.open[index] = !this.open[index];
                cx.notify();
            })),
        );
        if let Some((label, action)) = topic.action {
            buttons = buttons.child(
                button(("topic-action", index), label)
                    .outline()
                    .small()
                    .on_click(move |_, window, cx| match action {
                        Action::Backups => crate::backups::open(window, cx),
                        Action::Notifications => {
                            super::list::open(Setting::Notifications, window, cx)
                        }
                    }),
            );
        }
        plate.child(buttons).into_any_element()
    }
}

impl Render for Centre {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let intro = div()
            .pt_6()
            .px_6()
            .flex()
            .flex_col()
            .items_center()
            .gap_3()
            .child(hero_icon(Icon::ShieldCheck, l))
            .child(
                muted(
                    "We built Songbird so we can run it without reading your life. Here is exactly what our servers can and can't see.",
                    l,
                )
                .text_center(),
            );
        let sees = SEES
            .iter()
            .map(|line| point(Icon::Eye, l.p.muted_foreground, *line, l));
        let never = NEVER
            .iter()
            .map(|line| point(Icon::EyeOff, l.p.primary, *line, l));
        let mut page_body = div()
            .flex()
            .flex_col()
            .child(intro)
            .child(section_title("Songbird's servers can see", l))
            .child(group(sees, INSET_PLAIN, l))
            .child(section_title("Songbird never sees", l))
            .child(group(never, INSET_PLAIN, l))
            .child(
                div().px_4().pt_4().flex().child(
                    button("centre-details", "Read the details")
                        .outline()
                        .on_click(|_, window, cx| details(window, cx)),
                ),
            )
            .child(section_title("More about your privacy", l));
        let topics = topics();
        let mut cards = div().flex().flex_col().gap_3();
        for (index, topic) in topics.iter().enumerate() {
            cards = cards.child(self.topic(index, topic, cx, l));
        }
        page_body = page_body.child(cards).child(
            footnote(
                "This page is written from Songbird's threat model, the document our engineers build against.",
                l,
            )
            .mt_4(),
        );
        page(
            "What Songbird can see",
            "What Songbird can see",
            Vec::new(),
            page_body,
            window,
            cx,
        )
    }
}
