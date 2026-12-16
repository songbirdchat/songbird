//! Account and onboarding (ON-1..ON-12): creating the account with its username, the username
//! itself (only its hash and a proof reach the server, PROTOCOL §4.3), the username link,
//! finding someone by username or link, and invites. Carried over from the NSH app's
//! `backend/mod.rs` (`claim_username`, invites), `backend/username.rs` and
//! `chat::start_with_username`.

use serde_json::json;
use songbird_keys::username::{Username, UsernameError};
use songbird_proto::username_link::UsernameLink;

use crate::answers::{self, explain, incomplete};
use crate::core::{Account, Core, CoreError};
use crate::kv;
use crate::profile;
use crate::wire;

/// Why a username isn't one, in words.
///
/// # Errors
/// The reason, when it isn't.
pub fn check_username(name: &str) -> Result<(), &'static str> {
    match Username::parse(name.trim().trim_start_matches('@')) {
        Ok(_) => Ok(()),
        Err(UsernameError::Length) => Err("A username is 3 to 32 characters."),
        Err(UsernameError::Start) => Err("A username starts with a letter."),
        Err(UsernameError::Character) => Err("Use letters, numbers, _ and . only."),
        Err(UsernameError::Periods) => Err("No two dots in a row, and no dot at the end."),
    }
}

/// A username's claim body: its hash, then a proof over fresh randomness.
fn claim_body(name: &Username) -> Vec<u8> {
    let mut body = name.hash().to_vec();
    body.extend_from_slice(&name.proof(&wire::random::<32>()));
    body
}

/// Who a username or a link found.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Found {
    /// An account: open a chat with it.
    Account {
        /// Their account.
        account: [u8; 16],
        /// The username typed (or the link's).
        username: String,
    },
    /// A group the link joined.
    Group {
        /// The group.
        group: [u8; 16],
    },
    /// A group whose admins must let this account in first.
    WaitingForApproval,
}

/// Invites this account may make.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InviteAllowance {
    /// How many more codes it may create.
    pub allowance: u64,
    /// Whether the server takes new accounts only with a code.
    pub invite_only: bool,
}

/// The prefix of a username link.
const USER_LINK: &str = "https://songbird.chat/u#";
/// The prefix of a group link.
const GROUP_LINK: &str = "https://songbird.chat/g#";

impl Core {
    /// Creates the account (with `invite` on an invite-only server), then claims `username`.
    /// The account stands even when the username isn't saved; then the error says so, and
    /// [`Self::claim_username`] can try again.
    ///
    /// # Errors
    /// [`CoreError::Invalid`] for a username that isn't one (nothing is created);
    /// [`CoreError`] otherwise.
    pub async fn register_with_username(
        &self,
        invite: Option<String>,
        username: String,
    ) -> Result<Account, CoreError> {
        check_username(&username).map_err(CoreError::Invalid)?;
        let account = self.register(invite).await?;
        if let Err(e) = self.claim_username(username).await {
            return Err(CoreError::Refused(format!(
                "Your account is ready, but the username wasn't saved: {e}"
            )));
        }
        Ok(account)
    }

    /// Claims `name` for this account (`PUT /v1/username`); the old one is released (the
    /// server holds it 30 days) and the username link, which named it, is made again.
    ///
    /// # Errors
    /// [`CoreError::Invalid`] for a name that isn't a username; [`CoreError::Refused`] when
    /// it is taken.
    pub async fn claim_username(&self, name: String) -> Result<(), CoreError> {
        let s = self.session()?;
        let bare = name.trim().trim_start_matches('@').to_lowercase();
        let parsed = Username::parse(&bare).map_err(|_| {
            CoreError::Invalid(
                "Usernames are 3 to 32 letters, numbers, _ or ., and start with a letter.",
            )
        })?;
        let r = answers::call(&s.net, "PUT", "/v1/username", Some(claim_body(&parsed))).await?;
        if !(200..300).contains(&r.status) {
            return Err(explain(r.status, &r.body));
        }
        let had_link = s
            .actor
            .with(|m| {
                kv::get::<Option<String>>(&m.store, kv::key::USERNAME_LINK)
                    .flatten()
                    .is_some()
            })
            .await?;
        self.change_local_profile(|p| p.username = Some(bare.clone()))
            .await?;
        // The server dropped the old link with the old name.
        s.actor
            .with(|m| kv::put(&m.store, kv::key::USERNAME_LINK, &None::<String>))
            .await??;
        if had_link {
            self.make_username_link().await?;
        }
        Ok(())
    }

    /// Keeps a change to the profile without uploading it (what only this device shows).
    async fn change_local_profile(
        &self,
        change: impl FnOnce(&mut profile::MyProfile),
    ) -> Result<(), CoreError> {
        let s = self.session()?;
        let views = &self.shared().views;
        let mut p = views.profile.get();
        change(&mut p);
        let kept = p.clone();
        views.profile.set(p);
        profile::share(&s.records, &kept);
        s.actor
            .with(move |m| kv::put(&m.store, kv::key::PROFILE, &kept))
            .await??;
        Ok(())
    }

    /// This account's username link, once made.
    ///
    /// # Errors
    /// [`CoreError`].
    pub async fn username_link(&self) -> Result<Option<String>, CoreError> {
        let s = self.session()?;
        Ok(s.actor
            .with(|m| kv::get::<Option<String>>(&m.store, kv::key::USERNAME_LINK).flatten())
            .await?)
    }

    /// Makes the username link (again: the old one stops working). The username is sealed
    /// under a key that lives only in the link; the server keeps bytes it can't read.
    ///
    /// # Errors
    /// [`CoreError::Invalid`] without a username.
    pub async fn make_username_link(&self) -> Result<String, CoreError> {
        let s = self.session()?;
        let username = self
            .shared()
            .views
            .profile
            .get()
            .username
            .ok_or(CoreError::Invalid("Set a username first."))?;
        let (key, sealed) = songbird_app_core::username_link::seal_username(&username)?;
        let r = answers::call(&s.net, "PUT", "/v1/username/link", Some(sealed)).await?;
        let v = answers::ok_json(&r)?;
        let handle: [u8; 16] = v
            .get("handle")
            .and_then(serde_json::Value::as_str)
            .and_then(wire::unhex_array)
            .ok_or_else(incomplete)?;
        let link = UsernameLink { handle, key }.to_link();
        let kept = link.clone();
        s.actor
            .with(move |m| kv::put(&m.store, kv::key::USERNAME_LINK, &Some(kept)))
            .await??;
        Ok(link)
    }

    /// Opens someone's username link: their username and the link's handle.
    ///
    /// # Errors
    /// [`CoreError::Refused`] for a link that no longer works.
    pub async fn open_username_link(&self, link: &str) -> Result<(String, [u8; 16]), CoreError> {
        let s = self.session()?;
        let l = UsernameLink::parse(link.trim())
            .ok_or(CoreError::Invalid("That isn't a Songbird username link."))?;
        let path = format!("/v1/username/link/{}", wire::hex(&l.handle));
        let r = answers::call(&s.net, "GET", &path, None).await?;
        if r.status == 404 {
            return Err(CoreError::Refused(
                "This link no longer works. Ask them for a new one.".into(),
            ));
        }
        if r.status != 200 {
            return Err(explain(r.status, &r.body));
        }
        let name = songbird_app_core::username_link::open_username(&l.key, &r.body)
            .map_err(|_| CoreError::Refused("This link is damaged.".into()))?;
        Ok((name, l.handle))
    }

    /// Finds who `input` names: a username (with or without `@`), a username link, or a group
    /// link (which joins, or asks to). Their devices are checked now, so a changed identity
    /// shows here rather than at the first message.
    ///
    /// # Errors
    /// [`CoreError::Refused`] for no one, this account, or a changed safety number.
    pub async fn find(&self, input: String) -> Result<Found, CoreError> {
        let input = input.trim().to_owned();
        if input.starts_with(GROUP_LINK) {
            return self.join_by_link(input).await;
        }
        let (username, link) = if input.starts_with(USER_LINK) {
            let (name, handle) = self.open_username_link(&input).await?;
            (name, Some(handle))
        } else {
            (input.trim_start_matches('@').to_lowercase(), None)
        };
        let account = self.lookup(&username, link).await?;
        let s = self.session()?;
        // A supervised child's new contact waits for the parent's approval (D-0166).
        let name = username.clone();
        if !s
            .actor
            .with(move |m| crate::supervision::may_start(&m.store, &account, &name))
            .await?
        {
            return Err(CoreError::Refused(
                crate::supervision::NEEDS_APPROVAL.into(),
            ));
        }
        let known = username.clone();
        s.actor
            .run(move |m| {
                Box::pin(async move {
                    m.devices_of(&account, false).await?;
                    profile::remember_username(m, &account, &known);
                    Ok::<_, songbird_app_core::Error>(())
                })
            })
            .await?
            .map_err(|e| {
                CoreError::Refused(
                    match e {
                        songbird_app_core::Error::IdentityChanged => {
                            "This person's safety number changed."
                        }
                        _ => "Their devices couldn't be checked. Try again.",
                    }
                    .into(),
                )
            })?;
        let net = s.net.clone();
        let actor = s.actor.clone();
        self.spawn(async move { profile::refresh(&actor, &net, account).await });
        Ok(Found::Account { account, username })
    }

    /// The account holding `username` (`POST /v1/username/lookup`: only its hash leaves the
    /// device; `link`, a link's handle, finds an owner who isn't findable by username).
    async fn lookup(&self, username: &str, link: Option<[u8; 16]>) -> Result<[u8; 16], CoreError> {
        let s = self.session()?;
        let name =
            Username::parse(username).map_err(|_| CoreError::Invalid("That isn't a username."))?;
        let mut q = json!({ "hash": wire::hex(&name.hash()) });
        if let Some(h) = link
            && let Some(o) = q.as_object_mut()
        {
            o.insert("link".into(), serde_json::Value::String(wire::hex(&h)));
        }
        let r = answers::call(
            &s.net,
            "POST",
            "/v1/username/lookup",
            Some(q.to_string().into_bytes()),
        )
        .await?;
        if r.status == 404 {
            return Err(CoreError::Refused(
                "No one on Songbird has that username.".into(),
            ));
        }
        let v = answers::ok_json(&r)?;
        let account: [u8; 16] = v
            .get("account")
            .and_then(serde_json::Value::as_str)
            .and_then(wire::unhex_array)
            .ok_or_else(incomplete)?;
        if self.account().get().map(|a| a.id) == Some(account) {
            return Err(CoreError::Refused("That's you.".into()));
        }
        Ok(account)
    }

    /// How many invite codes this account may still make (`GET /v1/invites`).
    ///
    /// # Errors
    /// [`CoreError`].
    pub async fn invite_allowance(&self) -> Result<InviteAllowance, CoreError> {
        let s = self.session()?;
        let v = answers::json(&s.net, "GET", "/v1/invites", None).await?;
        Ok(InviteAllowance {
            allowance: v
                .get("allowance")
                .and_then(serde_json::Value::as_u64)
                .unwrap_or(0),
            invite_only: v
                .get("invite_only")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(true),
        })
    }

    /// Makes an invite code (`POST /v1/invites`), kept on this device: the only place that
    /// knows which codes are this account's (the server keeps no per-inviter list, D-0038).
    ///
    /// # Errors
    /// [`CoreError`].
    pub async fn create_invite(&self) -> Result<String, CoreError> {
        let s = self.session()?;
        let v = answers::json(&s.net, "POST", "/v1/invites", Some(json!({}))).await?;
        let code = v
            .get("code")
            .and_then(serde_json::Value::as_str)
            .map(str::to_owned)
            .ok_or_else(incomplete)?;
        let kept = code.clone();
        s.actor
            .with(move |m| {
                let mut mine: Vec<String> = kv::get_or_default(&m.store, kv::key::MY_INVITES);
                mine.push(kept);
                kv::put(&m.store, kv::key::MY_INVITES, &mine)
            })
            .await??;
        Ok(code)
    }

    /// The invite codes this account made, oldest first.
    ///
    /// # Errors
    /// [`CoreError`].
    pub async fn my_invites(&self) -> Result<Vec<String>, CoreError> {
        let s = self.session()?;
        Ok(s.actor
            .with(|m| kv::get_or_default(&m.store, kv::key::MY_INVITES))
            .await?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn usernames_are_checked_with_reasons() {
        assert!(check_username("ana.p").is_ok());
        assert!(check_username("@Ana_P").is_ok());
        assert_eq!(
            check_username("ab"),
            Err("A username is 3 to 32 characters.")
        );
        assert_eq!(
            check_username("1ana"),
            Err("A username starts with a letter.")
        );
        assert_eq!(
            check_username("an a"),
            Err("Use letters, numbers, _ and . only.")
        );
        assert_eq!(
            check_username("ana..p"),
            Err("No two dots in a row, and no dot at the end.")
        );
        assert_eq!(
            check_username("ana."),
            Err("No two dots in a row, and no dot at the end.")
        );
    }

    #[test]
    fn a_claim_is_the_hash_then_a_proof() {
        let name = Username::parse("ana.p").unwrap();
        let body = claim_body(&name);
        assert_eq!(body.get(..32), Some(name.hash().as_slice()));
        assert!(body.len() > 32);
    }
}
