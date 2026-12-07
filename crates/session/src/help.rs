//! The help articles (A13 help, the privacy centre's "Read the details"): a title, a one-line
//! summary and paragraphs, and the search over them. Carried over from the NSH app's
//! `plans/catalog.rs` so every app shows the same words. They ship inside the app: reading
//! help asks no server, so nobody learns what a person needed help with.

/// A help article.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Article {
    /// Stable, for links from other pages (`can-see`, `backups`, ...).
    pub id: &'static str,
    pub title: &'static str,
    pub summary: &'static str,
    pub body: &'static [&'static str],
}

/// Every article, in the order the help page lists them.
pub(crate) const ARTICLES: [Article; 10] = [
    Article {
        id: "can-see",
        title: "What Songbird can see",
        summary: "What our servers know, and what they never see.",
        body: &[
            "Your messages, calls, photos, files, group names and profile are end\u{2011}to\u{2011}end encrypted. Only the people in the chat can read them. Songbird's servers pass them on without being able to open them.",
            "To deliver messages, the servers need a little information: your account and devices, their public keys, when a device last connected, and encrypted messages waiting for delivery. Delivered messages are deleted from the server.",
            "Servers see your IP address while you are connected, as any internet service does. We don't log it. For calls, the call server sees a random name for each participant, never who you are.",
            "We never see your contacts, who you talk to in groups, or what you say. You can read every detail in the privacy centre.",
        ],
    },
    Article {
        id: "backups",
        title: "Backups",
        summary: "Keep your chats when you change phones.",
        body: &[
            "Backups are encrypted on your device with a key only you have, before they leave it. You can keep them on Songbird's servers, in an encrypted file, or in a cloud drive you choose.",
            "Write down your recovery key and keep it somewhere safe. Without it, nobody, not even Songbird, can open your backup.",
            "Turn backups on in You, then Chats, then Backups.",
        ],
    },
    Article {
        id: "safety-numbers",
        title: "Verifying safety numbers",
        summary: "Make sure you are talking to the right person.",
        body: &[
            "Every chat has a safety number. When yours matches the other person's, nobody can be listening in between.",
            "Open the chat, tap their name, then Verify safety number. Scan their code in person, or compare the 60 digits over a call you trust.",
            "If a safety number changes, it usually means they reinstalled Songbird or got a new phone. You'll see a calm notice in the chat, and you can verify again.",
        ],
    },
    Article {
        id: "from-whatsapp",
        title: "Switching from WhatsApp",
        summary: "Bring your friends, keep your groups going.",
        body: &[
            "Songbird works like the messenger you know: chats, groups, calls, voice messages, stickers and status lines.",
            "Invite friends with your invite link. When they join, a chat with you is waiting for them.",
            "While your friends switch, you can link WhatsApp and see those chats in Songbird. They stay end\u{2011}to\u{2011}end encrypted, but Meta can still see who you talk to and when.",
        ],
    },
    Article {
        id: "linking",
        title: "Using Songbird on a computer",
        summary: "Link a computer or tablet with a QR code.",
        body: &[
            "Open Songbird on your computer, then on your phone go to You, then Linked devices, then Link a device, and scan the code.",
            "Linked devices get their own keys. Your phone doesn't need to stay online.",
        ],
    },
    Article {
        id: "disappearing",
        title: "Disappearing messages",
        summary: "Messages that delete themselves after a while.",
        body: &[
            "Turn on disappearing messages in a chat's info. New messages disappear after 24 hours, 7 days or 4 weeks, for everyone in the chat.",
            "People can still take screenshots or photos of their screen, so only share what you are comfortable with.",
        ],
    },
    Article {
        id: "invites",
        title: "Invite codes and the beta",
        summary: "Why Songbird is invite-only for now.",
        body: &[
            "Songbird is in an invite-only beta so we can grow carefully and keep the service fast and reliable.",
            "Each person gets a few invite codes. You can see whether a code was used, but never who used it.",
        ],
    },
    Article {
        id: "plans",
        title: "Songbird Plus and Family",
        summary: "What Plus adds, and what stays free.",
        body: &[
            "Plus adds more linked devices, larger files, app icons, chat themes and priority support. Family gives Plus to up to 6 people.",
            "Security and privacy features are always free. A paid plan never changes how your messages are protected.",
            "You can cancel at any time. Your plan stays until the end of the period you paid for.",
        ],
    },
    Article {
        id: "notifications",
        title: "Notifications not arriving",
        summary: "What to check when messages arrive late.",
        body: &[
            "Check that notifications are allowed for Songbird in your phone's settings, and that battery saving isn't stopping it.",
            "Notifications are encrypted too. Your phone's push service only sees that something arrived, never what.",
        ],
    },
    Article {
        id: "delete-account",
        title: "Deleting your account",
        summary: "What happens when you leave.",
        body: &[
            "Go to You, then Account, then Delete account. Your account, devices and keys are removed from our servers.",
            "Messages you sent stay on the devices of the people who received them, as with any messenger.",
        ],
    },
];

/// The articles matching `query`: every word must be in one, a word in the title counts more
/// than one in the summary, which counts more than one in the body. All of them, in order, for
/// an empty query.
#[must_use]
pub fn search_help(query: &str) -> Vec<&'static Article> {
    let q = query.trim().to_lowercase();
    let words: Vec<&str> = q.split_whitespace().collect();
    let mut scored: Vec<(u32, usize)> = ARTICLES
        .iter()
        .enumerate()
        .filter_map(|(i, a)| {
            let title = a.title.to_lowercase();
            let summary = a.summary.to_lowercase();
            let body = a.body.join(" ").to_lowercase();
            let mut score = 0;
            for w in &words {
                score += if title.contains(w) {
                    6
                } else if summary.contains(w) {
                    3
                } else if body.contains(w) {
                    1
                } else {
                    return None;
                };
            }
            Some((score, i))
        })
        .collect();
    scored.sort_by(|a, b| b.0.cmp(&a.0).then(a.1.cmp(&b.1)));
    scored
        .into_iter()
        .filter_map(|(_, i)| ARTICLES.get(i))
        .collect()
}

/// The article with this id.
#[must_use]
pub fn help_article(id: &str) -> Option<&'static Article> {
    ARTICLES.iter().find(|a| a.id == id)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn first(query: &str) -> Option<&'static str> {
        search_help(query).first().map(|a| a.id)
    }

    #[test]
    fn search_ranks_titles_first_and_needs_every_word() {
        assert_eq!(search_help("").len(), ARTICLES.len());
        assert_eq!(first("backups"), Some("backups"));
        assert_eq!(first("safety number"), Some("safety-numbers"));
        assert_eq!(first("WhatsApp"), Some("from-whatsapp"));
        assert_eq!(search_help("zebra").len(), 0);
        assert_eq!(search_help("backups zebra").len(), 0);
    }

    #[test]
    fn every_article_has_a_unique_id() {
        for a in &ARTICLES {
            assert_eq!(help_article(a.id).map(|x| x.title), Some(a.title));
        }
        assert!(help_article("nope").is_none());
    }
}
