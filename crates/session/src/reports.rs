//! Reporting a stranger (PROTOCOL §5.14): what can be shown, and "Report and block".
//!
//! Only messages from someone this account hadn't answered yet can be reported: the server saw
//! who sent them. Nothing they wrote is sent unless the person picks it.

use songbird_app_core::messenger::{attachment_label, attachments_of, files_of};
use songbird_app_core::store::{MessageRow, Status};
use songbird_proto::report::Reason;

use crate::conversation::{body_of, message_in, preview};
use crate::core::{Core, CoreError};

/// The most messages one report shows.
const MAX_SHOWN: usize = 5;

/// What reporting someone could send.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Reportable {
    /// They wrote as a stranger, recently enough: they can be reported.
    pub provable: bool,
    /// Their newest messages that can be shown with it, oldest first.
    pub messages: Vec<ReportableMessage>,
}

/// A message that can be shown with a report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ReportableMessage {
    /// Its id.
    pub id: [u8; 16],
    /// When the server took it (ms).
    pub at_ms: u64,
    /// All its words, as they'd be sent: also what an edit replaced since.
    pub text: String,
    /// Photos, videos and files it carries: whoever reads the report can open them.
    pub files: u32,
}

/// Every word of a received `Content` a moderator would get, and how many files it opens.
fn words(content: &[u8]) -> (String, u32) {
    let Some(m) = message_in(content) else {
        return ("A message this app can't show".into(), 0);
    };
    let text = m.text.as_ref().map(|t| t.body.clone()).unwrap_or_default();
    let row = MessageRow {
        chat: [0; 16],
        author: [0; 16],
        id: [0; 16],
        sent_ms: 0,
        stored_ms: 0,
        text: text.clone(),
        content: content.to_vec(),
        status: Status::Delivered,
        edit_revision: 0,
    };
    let mut lines = Vec::new();
    if text.is_empty() {
        lines.push(preview(&body_of(&row, false)));
    } else {
        lines.push(text);
        for file in attachments_of(content) {
            lines.push(attachment_label(&file));
        }
    }
    for file in &m.attachments {
        lines.push(file.caption.clone());
        lines.push(file.file_name.clone());
    }
    if let Some(p) = &m.poll {
        lines.extend(p.options.iter().map(|o| format!("• {o}")));
    }
    if let Some(e) = &m.event {
        lines.push(e.description.clone());
        lines.extend(e.location.iter().map(|l| l.name.clone()));
        lines.extend(e.location.iter().map(|l| l.address.clone()));
    }
    if let Some(l) = &m.location {
        lines.push(l.address.clone());
    }
    if let Some(s) = &m.sticker {
        lines.push(s.description.clone());
    }
    for c in &m.contacts {
        lines.push(c.username.clone());
        lines.push(c.organization.clone());
        lines.extend(c.phones.iter().chain(&c.emails).cloned());
    }
    for p in &m.previews {
        lines.push(p.title.clone());
        lines.push(p.description.clone());
    }
    if let Some(q) = m.quote.as_ref().and_then(|q| q.text.as_ref()) {
        lines.push(format!("In reply to: {}", q.body));
    }
    // Said once: some of these are in the preview too.
    let mut said: Vec<String> = Vec::new();
    for line in lines {
        let line = line.trim();
        if !line.is_empty() && !said.iter().any(|s| s.contains(line)) {
            said.push(line.to_owned());
        }
    }
    let pictures = m.contacts.iter().filter(|c| c.avatar.is_some()).count()
        + m.previews.iter().filter(|p| p.image.is_some()).count()
        + m.quote.iter().filter(|q| q.thumbnail.is_some()).count();
    let files = files_of(&m).len() + pictures;
    (said.join("\n"), u32::try_from(files).unwrap_or(u32::MAX))
}

impl Core {
    /// What reporting `account` could send. Not `provable` for a contact, someone in a group, or
    /// a stranger who last wrote over 30 days ago: they can be blocked.
    ///
    /// # Errors
    /// [`CoreError`].
    pub async fn reportable(&self, account: [u8; 16]) -> Result<Reportable, CoreError> {
        let s = self.session()?;
        let proofs = s.actor.with(move |m| m.proofs(&account)).await??;
        let shown: Vec<_> = proofs.iter().filter(|p| !p.content.is_empty()).collect();
        let newest = shown.len().saturating_sub(MAX_SHOWN);
        Ok(Reportable {
            provable: !proofs.is_empty(),
            messages: shown
                .into_iter()
                .skip(newest)
                .map(|p| {
                    let (text, files) = words(&p.content);
                    ReportableMessage {
                        id: p.id,
                        at_ms: p.stamp.stamped_at_ms,
                        text,
                        files,
                    }
                })
                .collect(),
        })
    }

    /// Blocks `account`, then reports them: with no `messages`, only that they wrote. With some
    /// ([`Self::reportable`]'s), those are sent whole with `reason` (the protocol's codes).
    /// Answers whether the report went; the block stands either way, and asking again is safe.
    ///
    /// # Errors
    /// The block failed, so nothing was reported either; or `reason` or `messages` is wrong.
    pub async fn report_and_block(
        &self,
        account: [u8; 16],
        reason: u8,
        messages: Vec<[u8; 16]>,
    ) -> Result<bool, CoreError> {
        let reason = Reason::from_code(reason).ok_or(CoreError::Invalid("choose a reason"))?;
        if messages.len() > MAX_SHOWN {
            return Err(CoreError::Invalid("that's too many messages for a report"));
        }
        if !self.is_blocked(account).await? {
            self.block(account).await?;
        }
        let s = self.session()?;
        let sent = s
            .actor
            .run(move |m| Box::pin(async move { m.report(&account, reason, &messages).await }))
            .await?;
        if let Err(e) = &sent {
            log::warn!("a report wasn't sent: {e}");
        }
        Ok(sent.is_ok())
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, reason = "tests")]
mod tests {
    use super::*;
    use prost::Message as _;
    use songbird_content::schema::{self, Content, DataMessage, content::Body, data_message};

    fn content(m: schema::Message) -> Vec<u8> {
        Content {
            version: songbird_content::VERSION,
            required_version: 1,
            message_id: vec![3; 16],
            sent_at_ms: 1,
            body: Some(Body::Data(DataMessage {
                kind: Some(data_message::Kind::Message(m)),
                ..Default::default()
            })),
        }
        .encode_to_vec()
    }

    fn text(body: &str) -> schema::Text {
        schema::Text {
            body: body.into(),
            spans: Vec::new(),
        }
    }

    #[test]
    fn a_shown_message_says_every_word_and_file_that_goes() {
        let quoted = schema::Message {
            text: Some(text("first line\nsecond line")),
            quote: Some(schema::Quote {
                text: Some(text("what I said")),
                ..Default::default()
            }),
            ..Default::default()
        };
        assert_eq!(
            words(&content(quoted)),
            (
                "first line\nsecond line\nIn reply to: what I said".into(),
                0
            )
        );
        let photo = schema::Message {
            attachments: vec![schema::AttachmentPointer {
                content_type: "image/jpeg".into(),
                caption: "look".into(),
                ..Default::default()
            }],
            ..Default::default()
        };
        assert_eq!(words(&content(photo)), ("Photo\nlook".into(), 1));
        let poll = schema::Message {
            poll: Some(schema::PollCreate {
                question: "Which?".into(),
                options: vec!["this".into(), "that".into()],
                ..Default::default()
            }),
            ..Default::default()
        };
        assert_eq!(
            words(&content(poll)),
            ("Poll: Which?\n• this\n• that".into(), 0)
        );
        assert_eq!(words(b"\xff").1, 0);
    }
}
