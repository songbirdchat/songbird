//! Private, opt-out Stories. The selected audience stays on this device.
use crate::{Core, CoreError, actor::Core as Messenger, kv, wire};
use songbird_app_core::{
    attachments::{self, FileMeta},
    store::Frame,
};
use songbird_content::{schema::Story, validate};
use std::collections::HashSet;

const FRIENDS: &str = "app.story_friends";

fn locked(m: &Messenger) -> Result<Vec<String>, CoreError> {
    match m.store.secret(kv::key::LOCKED)? {
        None => Ok(vec![]),
        Some(bytes) => serde_json::from_slice(&bytes)
            .map_err(|_| CoreError::Invalid("cannot check locked chats")),
    }
}

fn available(m: &Messenger, person: &[u8; 16], hidden: &[String]) -> Result<bool, CoreError> {
    Ok(*person != m.local().account
        && !hidden.contains(&wire::hex(person))
        && !m.is_group(person)
        && m.store.is_accepted(person)?
        && !m.store.is_blocked(person)?
        && m.store.profile_key(person)?.is_some())
}

fn audience(m: &Messenger, peers: &[[u8; 16]]) -> Result<(), CoreError> {
    if !m.store.stories_enabled()?
        || peers.is_empty()
        || peers.len() > 64
        || peers.iter().collect::<HashSet<_>>().len() != peers.len()
    {
        return Err(CoreError::Invalid(
            "enable Stories and choose 1 to 64 people",
        ));
    }
    let hidden = locked(m)?;
    for peer in peers {
        if !available(m, peer, &hidden)? {
            return Err(CoreError::Invalid("check who can see this story"));
        }
    }
    Ok(())
}

fn frames(m: &Messenger) -> Result<Vec<Frame>, CoreError> {
    let hidden = locked(m)?;
    let mut list = m.store.stories(wire::now_ms())?;
    list.retain(|f| !hidden.contains(&wire::hex(&f.author)));
    Ok(list)
}

impl Core {
    /// Whether this device takes part.
    /// # Errors
    /// Device storage or session error.
    pub async fn stories_enabled(&self) -> Result<bool, CoreError> {
        Ok(self
            .session()?
            .actor
            .with(|m| m.store.stories_enabled())
            .await??)
    }
    /// Disabling also clears the local feed.
    /// # Errors
    /// Device storage or session error.
    pub async fn set_stories_enabled(&self, enabled: bool) -> Result<(), CoreError> {
        self.session()?
            .actor
            .with(move |m| m.store.set_stories_enabled(enabled, wire::now_ms()))
            .await??;
        Ok(())
    }
    /// The private audience shortcut, never expanded automatically.
    /// # Errors
    /// Device storage or session error.
    pub async fn close_friends(&self) -> Result<Vec<[u8; 16]>, CoreError> {
        self.session()?
            .actor
            .with(|m| {
                let hidden = locked(m)?;
                let mut list: Vec<[u8; 16]> = kv::get_or_default(&m.store, FRIENDS);
                list.retain(|p| available(m, p, &hidden).unwrap_or(false));
                Ok(list)
            })
            .await?
    }
    /// Replace the private shortcut.
    /// # Errors
    /// An unavailable recipient or storage error.
    pub async fn set_close_friends(&self, peers: Vec<[u8; 16]>) -> Result<(), CoreError> {
        self.session()?
            .actor
            .with(move |m| {
                if !peers.is_empty() {
                    audience(m, &peers)?;
                }
                kv::put(&m.store, FRIENDS, &peers)?;
                Ok(())
            })
            .await?
    }
    /// Latest frames, excluding blocked and locked people.
    /// # Errors
    /// Device storage or session error.
    pub async fn stories(&self) -> Result<Vec<Frame>, CoreError> {
        self.session()?.actor.with(|m| frames(m)).await?
    }
    /// Fetch media on demand only while this frame is visible.
    /// # Errors
    /// Unavailable, expired, failed verification or network error.
    pub async fn story_media(&self, author: [u8; 16], id: [u8; 16]) -> Result<Vec<u8>, CoreError> {
        let s = self.session()?;
        let get = move |m: &mut Messenger| {
            frames(m)?
                .into_iter()
                .find(|f| f.author == author && f.id == id)
                .and_then(|f| f.post.media)
                .ok_or(CoreError::Invalid("story unavailable"))
        };
        let pointer = s.actor.with(get).await??;
        let bytes = attachments::download(&s.net, &pointer).await?;
        if s.actor.with(get).await?? != pointer {
            return Err(CoreError::Invalid("story changed"));
        }
        Ok(bytes.to_vec())
    }
    /// Post privately to an explicit snapshot. Return the number of successful
    /// submissions so a partial send is never reported as a complete one.
    ///
    /// # Errors
    /// A closed audience, invalid frame, storage or upload failure.
    pub async fn post_story(
        &self,
        peers: Vec<[u8; 16]>,
        text: String,
        palette: u32,
        font: u32,
        mime: String,
        bytes: Vec<u8>,
    ) -> Result<u32, CoreError> {
        let s = self.session()?;
        let check = peers.clone();
        s.actor.with(move |m| audience(m, &check)).await??;
        let mut post = Story {
            text: text.trim().to_owned(),
            palette,
            font,
            media: None,
        };
        let invalid = CoreError::Invalid("check your story text, style and file (16 MB maximum)");
        if bytes.is_empty() != mime.is_empty() || bytes.len() > 16_777_216 {
            return Err(invalid);
        }
        if bytes.is_empty() {
            validate::story(&post).map_err(|_| invalid)?;
        } else {
            let (mut ptr, sealed) = attachments::encrypt(
                &bytes,
                &FileMeta {
                    content_type: mime,
                    ..FileMeta::default()
                },
            )?;
            ptr.object_id = vec![0; 32];
            post.media = Some(ptr);
            validate::story(&post).map_err(|_| invalid)?;
            let object = attachments::upload(&s.net, &sealed, peers.len() * 16).await?;
            if let Some(p) = &mut post.media {
                p.object_id = object.to_vec();
            }
        }
        let mut count = 0;
        for to in peers {
            let item = post.clone();
            let delivered = s
                .actor
                .run(move |m| {
                    Box::pin(async move {
                        if audience(m, &[to]).is_err() {
                            return false;
                        }
                        m.send_story(&to, item).await.is_ok()
                    })
                })
                .await?;
            count += u32::from(delivered);
        }
        Ok(count)
    }
}
