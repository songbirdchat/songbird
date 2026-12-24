//! A composer destination is carried by each operation. It is never ambient state.
use crate::{
    Error, Result,
    messenger::{Messenger, Net},
};
use songbird_content::schema::Message;

/// The end-to-end recipient and optional private story reference.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum SendTarget {
    /// An ordinary direct or group conversation.
    Chat([u8; 16]),
    /// A private message replying to one live story.
    Story {
        /// The only recipient.
        author: [u8; 16],
        /// The frame being answered.
        id: [u8; 16],
    },
}

impl std::fmt::Debug for SendTarget {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Chat(_) => "Chat(..)",
            Self::Story { .. } => "Story(..)",
        })
    }
}

impl From<[u8; 16]> for SendTarget {
    fn from(chat: [u8; 16]) -> Self {
        Self::Chat(chat)
    }
}

impl From<&[u8; 16]> for SendTarget {
    fn from(chat: &[u8; 16]) -> Self {
        Self::Chat(*chat)
    }
}

impl SendTarget {
    /// The actual chat, used for the outbox, transcript and attachment queue.
    #[must_use]
    pub fn chat(self) -> [u8; 16] {
        match self {
            Self::Chat(id) | Self::Story { author: id, .. } => id,
        }
    }

    pub(crate) fn apply<N: Net>(self, m: &Messenger<N>, message: &mut Message) -> Result<()> {
        if let Self::Story { author, id } = self {
            if message.quote.is_some()
                || message.forward_count != 0
                || m.is_group(&author)
                || !m
                    .store
                    .stories(crate::messenger::now_ms())?
                    .iter()
                    .any(|f| f.id == id && f.author == author && f.post.allow_replies)
            {
                return Err(Error::Malformed);
            }
            message.story_id = id.to_vec();
        }
        Ok(())
    }
}
