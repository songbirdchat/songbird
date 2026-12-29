//! Private, opt-out Stories. Only successful recipients accompany an own-device copy.
use crate::{Core, CoreError, actor::Core as Messenger, chats::locked, kv, wire};
use songbird_app_core::attachments::{self, FileMeta};
pub use songbird_app_core::store::Frame;
use songbird_content::{schema::Story, validate};
use std::collections::HashSet;

const FRIENDS: &str = "app.story_friends";

const INTERACTIONS: &str = "app.story_interactions";

/// Who liked which live post, as the author last saw it.
const LOOKED: &str = "app.story_looked";

type Looked = Vec<([u8; 16], Vec<[u8; 16]>)>;

/// Someone who opened, liked or answered a post of this account.
#[derive(Clone, PartialEq, Eq)]
pub struct StoryPerson {
    pub peer: [u8; 16],
    pub liked: bool,
    /// They share read receipts, so it is known that they opened it.
    pub seen: bool,
    /// Short answers that expire with the post. Replies in chat are in the chat.
    pub answers: Vec<String>,
}

impl std::fmt::Debug for StoryPerson {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("StoryPerson(..)")
    }
}

/// One row per person: who liked it first, then who answered, then who only opened it.
fn people(responses: Vec<([u8; 16], String)>, viewers: &[[u8; 16]]) -> Vec<StoryPerson> {
    let mut list: Vec<StoryPerson> = Vec::new();
    let mut add = |peer: [u8; 16], change: &dyn Fn(&mut StoryPerson)| {
        let at = list.iter().position(|p| p.peer == peer).unwrap_or_else(|| {
            list.push(StoryPerson {
                peer,
                liked: false,
                seen: false,
                answers: Vec::new(),
            });
            list.len() - 1
        });
        if let Some(person) = list.get_mut(at) {
            change(person);
        }
    };
    for (peer, text) in responses {
        add(peer, &|p| {
            if text.is_empty() {
                p.liked = true;
            } else {
                p.answers.push(text.clone());
            }
        });
    }
    for peer in viewers {
        add(*peer, &|p| p.seen = true);
    }
    list.sort_by_key(|p| (!p.liked, p.answers.is_empty()));
    list
}

// Only a fresh installation defaults to the chosen audience. Refuse an unreadable policy.
fn policy(m: &Messenger) -> Result<u8, CoreError> {
    match m.store.secret(INTERACTIONS)?.as_deref().map(Vec::as_slice) {
        None => Ok(3),
        Some([value @ 0..=3]) => Ok(*value),
        _ => Err(CoreError::Invalid("check story privacy")),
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

pub(crate) fn check_target(m: &Messenger, target: crate::SendTarget) -> Result<(), CoreError> {
    if let crate::SendTarget::Story { author, id } = target
        && (!available(m, &author, &locked(m)?)?
            || !m
                .store
                .stories(wire::now_ms())?
                .iter()
                .any(|f| f.id == id && f.author == author && f.post.allow_replies))
    {
        return Err(CoreError::Invalid(
            "This story is no longer available for replies.",
        ));
    }
    Ok(())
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

/// The most a kept picture of a post may take ([`Core::keep_story_picture`]).
const PICTURE_BYTES: usize = 64 * 1024;

fn frames(m: &Messenger) -> Result<Vec<Frame>, CoreError> {
    let hidden = locked(m)?;
    let mut list = m.store.stories(wire::now_ms())?;
    list.retain(|f| !hidden.contains(&wire::hex(&f.author)));
    list.extend(m.store.my_stories(m.local().account, wire::now_ms())?);
    Ok(list)
}

/// What this device can show of a live post without asking anyone.
#[derive(Debug)]
pub struct Preview {
    /// The post.
    pub frame: Frame,
    /// The small picture kept of it, or empty: it was never opened here.
    pub picture: Vec<u8>,
    /// This account's own photo or clip while no picture of it is kept, or empty: the app makes
    /// one of it and keeps that ([`Core::keep_story_picture`]).
    pub media: Vec<u8>,
}

/// The posts that can be shown now, by author and id.
pub(crate) fn live(m: &Messenger) -> HashSet<([u8; 16], [u8; 16])> {
    let posts = frames(m).unwrap_or_default();
    posts.into_iter().map(|f| (f.author, f.id)).collect()
}

fn responses(m: &Messenger, id: &[u8; 16]) -> Result<Vec<([u8; 16], String)>, CoreError> {
    let hidden = locked(m)?;
    let mut list = m.store.story_responses(id, wire::now_ms())?;
    let mut allowed: HashSet<_> = list.iter().map(|(p, _)| *p).collect();
    allowed.retain(|p| available(m, p, &hidden).unwrap_or(false));
    list.retain(|(p, _)| allowed.contains(p));
    Ok(list)
}

fn viewers(m: &Messenger, id: &[u8; 16]) -> Result<Vec<[u8; 16]>, CoreError> {
    let hidden = locked(m)?;
    let mut list = m.store.story_viewers(id, wire::now_ms())?;
    list.retain(|p| available(m, p, &hidden).unwrap_or(false));
    Ok(list)
}

impl Core {
    /// Last confirmed local preference, ready before the first Chats frame.
    /// No account or an unreadable preference keeps the rail hidden.
    pub fn stories_enabled_now(&self) -> bool {
        self.session().is_ok_and(|session| {
            session
                .stories_enabled
                .load(std::sync::atomic::Ordering::Acquire)
        })
    }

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
        let session = self.session()?;
        let visible = std::sync::Arc::clone(&session.stories_enabled);
        session
            .actor
            .with(move |m| {
                let result = m.store.set_stories_enabled(enabled, wire::now_ms());
                if result.is_ok() {
                    visible.store(enabled, std::sync::atomic::Ordering::Release);
                }
                result
            })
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
    /// Response policy for new posts on this device. Off, likes, close friends or audience.
    /// # Errors
    /// Device storage failure.
    pub async fn story_policy(&self) -> Result<u8, CoreError> {
        self.session()?.actor.with(|m| policy(m)).await?
    }

    /// Set which members of the selected audience may interact on future posts.
    /// # Errors
    /// Invalid mode or device storage failure.
    pub async fn set_story_policy(&self, mode: u8) -> Result<(), CoreError> {
        if mode > 3 {
            return Err(CoreError::Invalid("check story privacy"));
        }
        self.session()?
            .actor
            .with(move |m| m.store.put_secret(INTERACTIONS, &[mode]))
            .await??;
        Ok(())
    }

    /// Set a contact to normal (0), alerts (1) or hidden (2).
    /// # Errors
    /// Invalid contact, mode or storage failure.
    pub async fn set_story_delivery(&self, author: [u8; 16], mode: u8) -> Result<(), CoreError> {
        self.session()?
            .actor
            .with(move |m| {
                if !available(m, &author, &locked(m)?)? {
                    return Err(CoreError::Invalid("contact unavailable"));
                }
                m.store.set_story_delivery(&author, mode)?;
                Ok(())
            })
            .await?
    }

    /// Available contacts with an override. Pass 1 for alerts, 2 for hidden.
    /// # Errors
    /// Device storage failure.
    pub async fn story_contacts(&self, mode: u8) -> Result<Vec<[u8; 16]>, CoreError> {
        self.session()?
            .actor
            .with(move |m| {
                let hidden = locked(m)?;
                let mut list = m.store.story_delivery(mode)?;
                list.retain(|p| available(m, p, &hidden).unwrap_or(false));
                Ok(list)
            })
            .await?
    }

    /// Drain pending local alerts when the app is visible and unlocked.
    /// # Errors
    /// Device storage failure.
    pub async fn take_story_alerts(&self) -> Result<Vec<[u8; 16]>, CoreError> {
        self.session()?
            .actor
            .with(|m| {
                let hidden = locked(m)?;
                let mut list = m.store.take_story_alerts(wire::now_ms())?;
                list.retain(|p| available(m, p, &hidden).unwrap_or(false));
                Ok(list)
            })
            .await?
    }

    /// A like (true/false) or a short private response for this frame.
    /// # Errors
    /// Unavailable contact, closed response, delivery or storage failure.
    pub async fn respond_story(
        &self,
        author: [u8; 16],
        id: [u8; 16],
        like: Option<bool>,
        text: String,
    ) -> Result<(), CoreError> {
        if text.len() > 1024
            || if like.is_some() {
                !text.is_empty()
            } else {
                text.trim().is_empty()
            }
        {
            return Err(CoreError::Invalid("check your reply (1024 bytes maximum)"));
        }
        self.session()?
            .actor
            .run(move |m| {
                Box::pin(async move {
                    if !available(m, &author, &locked(m)?)? {
                        return Err(CoreError::Invalid("contact unavailable"));
                    }
                    m.respond_story(&author, &id, like, text).await?;
                    Ok(())
                })
            })
            .await?
    }

    /// Explicit responses on a live post. These do not imply a read receipt.
    /// # Errors
    /// Device storage failure.
    pub async fn story_responses(
        &self,
        id: [u8; 16],
    ) -> Result<Vec<([u8; 16], String)>, CoreError> {
        self.session()?
            .actor
            .with(move |m| responses(m, &id))
            .await?
    }

    /// Everyone who liked, answered or, with read receipts on, opened a live post of this
    /// account. Its likes count as looked at from now on.
    /// # Errors
    /// Device storage failure.
    pub async fn story_activity(&self, id: [u8; 16]) -> Result<Vec<StoryPerson>, CoreError> {
        let receipts = self.shared().views.settings.get().read_receipts;
        self.session()?
            .actor
            .with(move |m| {
                let viewers = if receipts { viewers(m, &id)? } else { vec![] };
                let list = people(responses(m, &id)?, &viewers);
                let likes: Vec<_> = list.iter().filter(|p| p.liked).map(|p| p.peer).collect();
                let live = m.store.my_stories(m.local().account, wire::now_ms())?;
                let before: Looked = kv::get_or_default(&m.store, LOOKED);
                let mut looked = before.clone();
                looked.retain(|(post, _)| *post != id && live.iter().any(|f| f.id == *post));
                if !likes.is_empty() {
                    looked.push((id, likes));
                }
                if looked != before {
                    kv::put(&m.store, LOOKED, &looked)?;
                }
                Ok(list)
            })
            .await?
    }

    /// How many likes on this account's live posts it hasn't looked at yet.
    /// # Errors
    /// Device storage failure.
    pub async fn new_story_likes(&self) -> Result<u32, CoreError> {
        self.session()?
            .actor
            .with(|m| {
                let looked: Looked = kv::get_or_default(&m.store, LOOKED);
                let mut new = 0;
                for post in m.store.my_stories(m.local().account, wire::now_ms())? {
                    let known = looked.iter().find(|(id, _)| *id == post.id);
                    new += responses(m, &post.id)?
                        .iter()
                        .filter(|(peer, text)| {
                            text.is_empty() && known.is_none_or(|(_, seen)| !seen.contains(peer))
                        })
                        .count();
                }
                Ok(u32::try_from(new).unwrap_or(u32::MAX))
            })
            .await?
    }

    /// Latest frames, excluding blocked and locked people.
    /// # Errors
    /// Device storage or session error.
    pub async fn stories(&self) -> Result<Vec<Frame>, CoreError> {
        self.session()?.actor.with(|m| frames(m)).await?
    }
    /// Remember playback locally. Report it only when receipts are enabled.
    /// # Errors
    /// Session, storage or delivery failure.
    pub async fn view_story(&self, author: [u8; 16], id: [u8; 16]) -> Result<(), CoreError> {
        let views = std::sync::Arc::clone(&self.shared().views);
        self.session()?
            .actor
            .run(move |m| {
                Box::pin(async move {
                    if available(m, &author, &locked(m)?)? && m.store.stories_enabled()? {
                        m.store.mark_story_opened(&author, &id, wire::now_ms())?;
                        if views.settings.get().read_receipts {
                            m.view_story(&author, &id).await?;
                        }
                    }
                    Ok(())
                })
            })
            .await?
    }

    /// The authenticated viewers of a local frame, subject to receipt and contact privacy.
    /// # Errors
    /// Session or storage failure.
    pub async fn story_viewers(&self, id: [u8; 16]) -> Result<Vec<[u8; 16]>, CoreError> {
        let views = std::sync::Arc::clone(&self.shared().views);
        self.session()?
            .actor
            .with(move |m| {
                if !views.settings.get().read_receipts {
                    return Ok(vec![]);
                }
                viewers(m, &id)
            })
            .await?
    }

    /// Delete one local post and send an encrypted retraction to its actual audience.
    /// Returns how many submissions failed. Old clients may retain their copy until expiry.
    /// # Errors
    /// Not a live local post or storage failure.
    pub async fn delete_story(&self, id: [u8; 16]) -> Result<u32, CoreError> {
        let s = self.session()?;
        let peers = s
            .actor
            .with(move |m| {
                let me = m.local().account;
                m.store.remove_my_story(&me, &id, wire::now_ms())
            })
            .await??;
        self.own_stories_changed();
        let _ = s
            .actor
            .run(move |m| Box::pin(async move { m.sync_own_story(id, true).await }))
            .await;
        // A service may accept connections before its mailbox is ready.
        // Wait outside the actor, once per round for the entire audience.
        // Never repeat a successful submission or expand the original list.
        let mut pending = peers;
        let mut missed = 0;
        for delay in [0, 1, 2, 4] {
            if pending.is_empty() {
                break;
            }
            if delay > 0 {
                tokio::time::sleep(std::time::Duration::from_secs(delay)).await;
            }
            for peer in std::mem::take(&mut pending) {
                let sent = s
                    .actor
                    .run(move |m| Box::pin(async move { m.delete_story_for(&peer, &id).await }))
                    .await?;
                match sent {
                    Ok(()) => {}
                    Err(songbird_app_core::Error::Server(503)) if delay < 4 => pending.push(peer),
                    Err(_) => missed += 1,
                }
            }
        }
        Ok(missed)
    }

    /// Fetch media on demand only while this frame is visible.
    /// # Errors
    /// Unavailable, expired, failed verification or network error.
    pub async fn story_media(&self, author: [u8; 16], id: [u8; 16]) -> Result<Vec<u8>, CoreError> {
        let s = self.session()?;
        let own = s
            .actor
            .with(move |m| {
                if author == m.local().account {
                    m.store.my_story_media(&id, wire::now_ms()).map(Some)
                } else {
                    Ok(None)
                }
            })
            .await??;
        let mine = own.is_some();
        if let Some(media) = own.filter(|v| !v.is_empty()) {
            return Ok(media);
        }
        let get = move |m: &mut Messenger| {
            frames(m)?
                .into_iter()
                .find(|f| f.author == author && f.id == id)
                .map(|f| f.post.media)
                .ok_or(CoreError::Invalid("story unavailable"))
        };
        let Some(pointer) = s.actor.with(get).await?? else {
            return if mine {
                Ok(Vec::new())
            } else {
                Err(CoreError::Invalid("story unavailable"))
            };
        };
        let bytes = attachments::download_unconfirmed(&s.net, &pointer).await?;
        if s.actor.with(get).await??.as_ref() != Some(&pointer) {
            return Err(CoreError::Invalid("story changed"));
        }
        let media = bytes.to_vec();
        let media = if mine {
            s.actor
                .with(move |m| {
                    m.store.cache_story_media(&id, wire::now_ms(), &media)?;
                    Ok::<_, CoreError>(media)
                })
                .await??
        } else {
            media
        };
        attachments::confirm_download(&s.net, &pointer).await;
        Ok(media)
    }
    /// Keeps a small picture of a post this device just showed, for the line above answers to it.
    /// It stays on this device and goes with the post.
    /// # Errors
    /// Not a small JPEG, or a session or storage failure.
    pub async fn keep_story_picture(
        &self,
        author: [u8; 16],
        id: [u8; 16],
        jpeg: Vec<u8>,
    ) -> Result<(), CoreError> {
        if !jpeg.starts_with(&[0xff, 0xd8, 0xff]) || jpeg.len() > PICTURE_BYTES {
            return Err(CoreError::Invalid("a story's picture is a small JPEG"));
        }
        self.session()?
            .actor
            .with(move |m| {
                let theirs = (author != m.local().account).then_some(&author);
                m.store
                    .keep_story_picture(theirs, &id, &jpeg, wire::now_ms())
            })
            .await??;
        Ok(())
    }

    /// A live post an answer is about, as this device can show it. Asks nobody: one that is gone
    /// or hidden is `None`.
    /// # Errors
    /// Session or storage failure.
    pub async fn story_preview(
        &self,
        author: [u8; 16],
        id: [u8; 16],
    ) -> Result<Option<Preview>, CoreError> {
        self.session()?
            .actor
            .with(move |m| {
                let Some(frame) = frames(m)?
                    .into_iter()
                    .find(|f| f.author == author && f.id == id)
                else {
                    return Ok(None);
                };
                let mine = author == m.local().account;
                let picture = m.store.story_picture((!mine).then_some(&author), &id)?;
                let media = if picture.is_none() && mine {
                    m.store.my_story_media(&id, wire::now_ms())?
                } else {
                    Vec::new()
                };
                Ok(Some(Preview {
                    frame,
                    picture: picture.unwrap_or_default(),
                    media,
                }))
            })
            .await?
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
        let (mode, friends) = s
            .actor
            .with(move |m| {
                audience(m, &check)?;
                let friends: Vec<[u8; 16]> = kv::get_or_default(&m.store, FRIENDS);
                Ok::<_, CoreError>((policy(m)?, friends))
            })
            .await??;
        let mut post = Story {
            text: text.trim().to_owned(),
            palette,
            font,
            media: None,
            allow_likes: mode != 0,
            allow_replies: mode >= 2,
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
            let object = attachments::upload(&s.net, &sealed, (peers.len() + 1) * 16).await?;
            if let Some(p) = &mut post.media {
                p.object_id = object.to_vec();
            }
        }
        let reached = Self::publish_story(&s, peers, post, bytes, mode, friends).await?;
        self.own_stories_changed();
        Ok(reached)
    }

    /// The screens that show stories read them again, as they do when one arrives.
    fn own_stories_changed(&self) {
        self.shared().views.touch(); // answers in an open chat show their story
        let changed = songbird_app_core::messenger::Received::StoriesChanged;
        let _ = self
            .shared()
            .events
            .send(crate::CoreEvent::Received(changed));
    }

    async fn publish_story(
        s: &crate::core::Session,
        peers: Vec<[u8; 16]>,
        post: Story,
        bytes: Vec<u8>,
        mode: u8,
        friends: Vec<[u8; 16]>,
    ) -> Result<u32, CoreError> {
        let mut count = 0;
        let id = wire::random();
        let sent = wire::now_ms();
        let mut local = Some(bytes);
        let mut pending = peers;
        for delay in [0, 1, 2] {
            if pending.is_empty() {
                break;
            }
            if delay > 0 {
                tokio::time::sleep(std::time::Duration::from_secs(delay)).await;
            }
            for to in std::mem::take(&mut pending) {
                let media = local.take();
                let item = post.clone();
                let can_reply = mode == 3 || (mode == 2 && friends.contains(&to));
                let delivered = s
                    .actor
                    .run(move |m| {
                        Box::pin(async move {
                            if audience(m, &[to]).is_err()
                                || (media.is_none()
                                    && !m
                                        .store
                                        .my_stories(m.local().account, wire::now_ms())?
                                        .iter()
                                        .any(|f| f.id == id))
                            {
                                return Ok::<_, CoreError>((false, media, false));
                            }
                            let mut personal = item.clone();
                            personal.allow_replies = can_reply;
                            if let Err(e) = m.send_story(&to, id, sent, personal).await {
                                return Ok((
                                    false,
                                    media,
                                    matches!(e, songbird_app_core::Error::Server(503)),
                                ));
                            }
                            m.store.record_story_send(
                                &id,
                                &to,
                                media.as_deref().map(|bytes| (&item, bytes)),
                                sent,
                                can_reply,
                            )?;
                            Ok((true, None, false))
                        })
                    })
                    .await??;
                local = delivered.1;
                count += u32::from(delivered.0);
                if delivered.2 && delay < 2 {
                    pending.push(to);
                }
            }
        }
        // Recipient success must not be rolled back by an unavailable companion.
        if count > 0 {
            let _ = s
                .actor
                .run(move |m| Box::pin(async move { m.sync_own_story(id, false).await }))
                .await;
        }
        Ok(count)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everyone_has_one_row_and_who_responded_comes_first() {
        let (one, two, three) = ([1; 16], [2; 16], [3; 16]);
        let list = people(
            vec![
                (two, "hi".into()),
                (three, String::new()),
                (two, "👏".into()),
            ],
            &[one, three],
        );
        let short: Vec<_> = list
            .iter()
            .map(|p| (p.peer, p.liked, p.seen, p.answers.len()))
            .collect();
        assert_eq!(
            short,
            [
                (three, true, true, 0),
                (two, false, false, 2),
                (one, false, true, 0)
            ]
        );
        assert!(!format!("{list:?}").contains("hi"));
    }
}
