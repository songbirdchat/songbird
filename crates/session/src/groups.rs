//! Groups, channels and communities (GR-1..GR-20): creating them, members and roles, the
//! policy, info, invite links and join requests, the change log, and the account's groups
//! following it to its other devices (PROTOCOL §6.3 rule 5, §10.2, D-0167): every device keeps
//! a synced record `g/<group, hex>` = `1` per group, and a device that finds one for a group it
//! isn't in joins by external commit. Carried over from the NSH app's `backend/group_sync.rs`
//! and its group screens' calls.

use songbird_groups::roles::{FLAG_APPROVAL, Role};
use songbird_types::AccountId;

use crate::actor::Actor;
use crate::core::{Core, CoreError};
use crate::kv;
use crate::onboarding::Found;
use crate::profile::{self, Names};
use crate::records::Records;
use crate::wire;

/// The most members a group takes at creation (more can be added later, up to the server's
/// limit).
pub const MAX_START_MEMBERS: usize = 256;
/// The longest group title.
pub const MAX_TITLE_CHARS: usize = 100;
/// The longest group description.
pub const MAX_ABOUT_CHARS: usize = 2048;

/// A member and their role.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Member {
    /// Their account.
    pub account: [u8; 16],
    /// Their name, as this device knows it.
    pub name: String,
    /// Their role.
    pub role: Role,
    /// This account.
    pub me: bool,
}

/// What the group allows, by the least role for each action.
#[allow(
    clippy::struct_excessive_bools,
    reason = "independent flags a screen shows"
)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct GroupPolicy {
    /// Only admins send (an announcement group).
    pub admins_send: bool,
    /// Only admins add people.
    pub admins_add: bool,
    /// Only admins edit the info.
    pub admins_edit: bool,
    /// Only admins start calls.
    pub admins_call: bool,
    /// Joining by link waits for an admin.
    pub approval: bool,
}

/// A group as its info screen shows it.
/// What an invite link was made with (MSG-88): kept by the device that made it, so the info
/// screen shows the live link's settings rather than the next one's.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, serde::Serialize, serde::Deserialize)]
pub struct LinkTerms {
    /// Joins wait for an admin.
    pub approval: bool,
    /// When it stops working (ms; 0 never).
    pub expires_ms: u64,
    /// How many joins it allows (0 any).
    pub max_uses: u32,
}

fn link_terms_key(gid: &[u8; 16]) -> String {
    format!("app.group_link_terms.{}", wire::hex(gid))
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "what the info screen shows and offers: independent facts, not a state machine"
)]
pub struct GroupInfo {
    /// The group.
    pub id: [u8; 16],
    /// Its title.
    pub title: String,
    /// Its description.
    pub about: String,
    /// A channel.
    pub channel: bool,
    /// This account's role.
    pub my_role: Role,
    /// The members, owners and admins first.
    pub members: Vec<Member>,
    /// The policy.
    pub policy: GroupPolicy,
    /// The invite link this device made, if any.
    pub link: Option<String>,
    /// What that link was made with (MSG-88), when this device made it with them.
    pub link_terms: Option<LinkTerms>,
    /// This account may edit the info.
    pub may_edit: bool,
    /// This account may manage links.
    pub may_manage_links: bool,
    /// This account may pin messages and delete other people's for everyone (moderators and
    /// above, fixed by the protocol).
    pub may_moderate: bool,
    /// Its members send each other delivered and read receipts: groups of up to 32 people,
    /// never channels (D-0341).
    pub receipts: bool,
}

/// A line of the group's change log.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Change {
    /// When (the committer's clock, ms).
    pub at_ms: u64,
    /// What, in words ("Ana added Mihai").
    pub text: String,
}

/// Records that the account is in `gid` (or no longer is).
pub(crate) fn mark(records: &Records, gid: &[u8; 16], in_it: bool) {
    let k = format!("g/{}", wire::hex(gid));
    if records.get(&k).is_some() != in_it {
        records.put(&k, in_it.then(|| "1".to_owned()));
    }
}

/// Records every group this device is in, then joins those the account is in that this device
/// isn't (by external commit). Answers whether it joined any.
pub(crate) async fn sync(actor: &Actor, records: &Records) -> bool {
    let wanted: Vec<[u8; 16]> = records
        .under("g/")
        .into_iter()
        .filter_map(|(k, _)| wire::unhex_array(k.strip_prefix("g/")?))
        .collect();
    let mine = actor
        .with(|m| {
            m.store
                .chats()
                .unwrap_or_default()
                .into_iter()
                .filter(|c| c.group && m.in_group(&c.id).unwrap_or(false))
                .map(|c| c.id)
                .collect::<Vec<_>>()
        })
        .await
        .unwrap_or_default();
    for gid in &mine {
        mark(records, gid, true);
    }
    let missing: Vec<[u8; 16]> = wanted.into_iter().filter(|g| !mine.contains(g)).collect();
    if missing.is_empty() {
        return false;
    }
    actor
        .run(move |m| {
            Box::pin(async move {
                let mut joined = false;
                for gid in missing {
                    if m.in_group(&gid).unwrap_or(true) {
                        continue;
                    }
                    match m.join_own_group(&gid).await {
                        Ok(()) => joined = true,
                        Err(e) => log::info!("an account's group wasn't joined here: {e}"),
                    }
                }
                joined
            })
        })
        .await
        .unwrap_or(false)
}

/// A change log line in words.
fn describe(
    names: &Names,
    me: &[u8; 16],
    c: &songbird_app_core::mls::client::LoggedChange,
) -> String {
    use songbird_content::schema::group_update::Kind;
    let who = |a: &[u8; 16]| {
        if a == me {
            "You".to_owned()
        } else {
            profile::display_name(names, a)
        }
    };
    let them = c
        .subjects
        .iter()
        .map(|a| {
            if a == me {
                "you".to_owned()
            } else {
                profile::display_name(names, a)
            }
        })
        .collect::<Vec<_>>()
        .join(", ");
    let actor = who(&c.actor);
    match c.kind {
        Kind::Created => format!("{actor} created the group"),
        Kind::ChannelCreated => format!("{actor} created the channel"),
        Kind::MembersAdded => format!("{actor} added {them}"),
        Kind::MembersRemoved => format!("{actor} removed {them}"),
        Kind::MemberLeft => format!("{actor} left"),
        Kind::MemberJoinedByLink => format!("{actor} joined with the link"),
        Kind::TitleChanged => format!("{actor} changed the group name"),
        Kind::DescriptionChanged => format!("{actor} changed the description"),
        Kind::AvatarChanged => format!("{actor} changed the group photo"),
        Kind::SettingsChanged => format!("{actor} changed the group's settings"),
        Kind::RoleChanged => format!("{actor} changed {them}'s role"),
        Kind::ChannelSubscribersChanged => format!("{actor} changed the subscribers"),
        Kind::DeviceJoined => format!("{actor} added a device"),
        Kind::Unspecified => format!("{actor} changed the group"),
    }
}

fn check_title(title: &str) -> Result<String, CoreError> {
    let t = title.trim().to_owned();
    if t.is_empty() || t.chars().count() > MAX_TITLE_CHARS {
        return Err(CoreError::Invalid("a group's name is 1 to 100 characters"));
    }
    Ok(t)
}

impl Core {
    /// After a group change: the synced group records follow, and the list is rebuilt.
    fn group_changed(&self, gid: [u8; 16], in_it: bool) {
        if let Ok(s) = self.session() {
            mark(&s.records, &gid, in_it);
        }
        self.shared().views.touch();
    }

    /// Creates a group with `members`; the answer is its id.
    ///
    /// # Errors
    /// [`CoreError::Invalid`] for a name the screens refuse.
    pub async fn create_group(
        &self,
        title: String,
        members: Vec<[u8; 16]>,
    ) -> Result<[u8; 16], CoreError> {
        let title = check_title(&title)?;
        if members.len() > MAX_START_MEMBERS {
            return Err(CoreError::Invalid("start a group with up to 256 people"));
        }
        let s = self.session()?;
        let gid = s
            .actor
            .run(move |m| Box::pin(async move { m.create_group(&title, &members).await }))
            .await??;
        self.group_changed(gid, true);
        Ok(gid)
    }

    /// Creates a channel; the answer is its id.
    ///
    /// # Errors
    /// [`CoreError::Invalid`] for a name the screens refuse.
    pub async fn create_channel(&self, title: String) -> Result<[u8; 16], CoreError> {
        let title = check_title(&title)?;
        let s = self.session()?;
        let gid = s
            .actor
            .run(move |m| {
                Box::pin(async move { m.create_channel(wire::random::<16>(), &title).await })
            })
            .await??;
        self.group_changed(gid, true);
        Ok(gid)
    }

    /// Creates a community around its announcement group (whose id is the community's).
    ///
    /// # Errors
    /// [`CoreError::Invalid`] for a name the screens refuse.
    pub async fn create_community(
        &self,
        title: String,
        members: Vec<[u8; 16]>,
    ) -> Result<[u8; 16], CoreError> {
        let title = check_title(&title)?;
        let s = self.session()?;
        let cid = s
            .actor
            .run(move |m| {
                Box::pin(async move {
                    m.create_community(wire::random::<16>(), &title, &members)
                        .await
                })
            })
            .await??;
        self.group_changed(cid, true);
        Ok(cid)
    }

    /// Puts a group this account admins into a community it admins.
    ///
    /// # Errors
    /// [`CoreError`].
    pub async fn community_add_group(&self, cid: [u8; 16], gid: [u8; 16]) -> Result<(), CoreError> {
        let s = self.session()?;
        Ok(s.actor
            .run(move |m| Box::pin(async move { m.community_add_group(&cid, &gid).await }))
            .await??)
    }

    /// A community's groups (`None`: not a community this account can read).
    ///
    /// # Errors
    /// [`CoreError`].
    pub async fn community_groups(
        &self,
        cid: [u8; 16],
    ) -> Result<Option<Vec<[u8; 16]>>, CoreError> {
        let s = self.session()?;
        Ok(s.actor
            .run(move |m| Box::pin(async move { m.community_groups(&cid).await }))
            .await??)
    }

    /// A group's info, members and policy.
    ///
    /// # Errors
    /// [`CoreError`].
    pub async fn group_info(&self, gid: [u8; 16]) -> Result<GroupInfo, CoreError> {
        let s = self.session()?;
        Ok(s.actor
            .with(move |m| {
                let me = m.local().account;
                let names: Names = kv::get_or_default(&m.store, kv::key::NAMES);
                let roles = m.group_roles(&gid)?;
                let my = AccountId::from_bytes(me);
                let mut members: Vec<Member> = m
                    .group_accounts(&gid)?
                    .unwrap_or_default()
                    .into_iter()
                    .map(|a| Member {
                        name: if a == me {
                            "You".to_owned()
                        } else {
                            profile::display_name(&names, &a)
                        },
                        role: roles.role(&AccountId::from_bytes(a)),
                        me: a == me,
                        account: a,
                    })
                    .collect();
                members.sort_by(|a, b| {
                    b.role
                        .as_u8()
                        .cmp(&a.role.as_u8())
                        .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
                });
                let p = roles.policy;
                Ok::<_, songbird_app_core::Error>(GroupInfo {
                    id: gid,
                    title: m.group_title(&gid)?,
                    about: m.group_about(&gid)?,
                    channel: p.is_channel(),
                    my_role: roles.role(&my),
                    policy: GroupPolicy {
                        admins_send: p.send >= Role::Admin,
                        admins_add: p.add >= Role::Admin,
                        admins_edit: p.edit_info >= Role::Admin,
                        admins_call: p.call >= Role::Admin,
                        approval: p.flags & FLAG_APPROVAL != 0,
                    },
                    link_terms: m
                        .group_link(&gid)?
                        .and_then(|_| kv::get::<LinkTerms>(&m.store, &link_terms_key(&gid))),
                    link: m.group_link(&gid)?,
                    may_edit: roles.may_edit_info(&my),
                    may_manage_links: roles.may_manage_links(&my),
                    may_moderate: roles.may_delete_others(&my),
                    receipts: m.group_sends_receipts(&gid),
                    members,
                })
            })
            .await??)
    }

    /// Adds people to a group.
    ///
    /// # Errors
    /// [`CoreError`].
    pub async fn add_members(
        &self,
        gid: [u8; 16],
        accounts: Vec<[u8; 16]>,
    ) -> Result<(), CoreError> {
        let s = self.session()?;
        s.actor
            .run(move |m| Box::pin(async move { m.add_members(&gid, &accounts).await }))
            .await??;
        self.shared().views.touch();
        Ok(())
    }

    /// Removes people from a group.
    ///
    /// # Errors
    /// [`CoreError`].
    pub async fn remove_members(
        &self,
        gid: [u8; 16],
        accounts: Vec<[u8; 16]>,
    ) -> Result<(), CoreError> {
        let s = self.session()?;
        s.actor
            .run(move |m| Box::pin(async move { m.remove_members(&gid, &accounts).await }))
            .await??;
        self.shared().views.touch();
        Ok(())
    }

    /// Leaves a group (its chat stays, read-only, until deleted).
    ///
    /// # Errors
    /// [`CoreError`].
    pub async fn leave_group(&self, gid: [u8; 16]) -> Result<(), CoreError> {
        let s = self.session()?;
        s.actor
            .run(move |m| Box::pin(async move { m.leave_group(&gid).await }))
            .await??;
        self.group_changed(gid, false);
        Ok(())
    }

    /// Gives a member another role.
    ///
    /// # Errors
    /// [`CoreError`] (a role this account may not give is refused by every member too).
    pub async fn set_role(
        &self,
        gid: [u8; 16],
        account: [u8; 16],
        role: Role,
    ) -> Result<(), CoreError> {
        let s = self.session()?;
        Ok(s.actor
            .run(move |m| Box::pin(async move { m.set_role(&gid, &account, role).await }))
            .await??)
    }

    /// Changes the group's policy.
    ///
    /// # Errors
    /// [`CoreError`] (only admins may).
    pub async fn set_group_policy(
        &self,
        gid: [u8; 16],
        policy: GroupPolicy,
    ) -> Result<(), CoreError> {
        let s = self.session()?;
        s.actor
            .run(move |m| Box::pin(async move { m.set_group_policy_from(&gid, policy).await }))
            .await??;
        self.shared().views.touch();
        Ok(())
    }

    /// Renames the group and changes its description (`None`: unchanged).
    ///
    /// # Errors
    /// [`CoreError`].
    pub async fn set_group_info(
        &self,
        gid: [u8; 16],
        title: Option<String>,
        about: Option<String>,
    ) -> Result<(), CoreError> {
        let title = title.map(|t| check_title(&t)).transpose()?;
        if about
            .as_ref()
            .is_some_and(|a| a.chars().count() > MAX_ABOUT_CHARS)
        {
            return Err(CoreError::Invalid(
                "a description is at most 2048 characters",
            ));
        }
        let s = self.session()?;
        s.actor
            .run(move |m| {
                Box::pin(async move {
                    m.set_group_info(&gid, title.as_deref(), about.as_deref())
                        .await
                })
            })
            .await??;
        self.shared().views.touch();
        Ok(())
    }

    /// Sets a group's photo (GAP-20, D-0240), or takes it away (`None`): `image` (a JPEG the app
    /// made small, at most 640 pixels a side) is sealed under a fresh key, uploaded to the
    /// group's slot, and the object and key go to the members inside the group. For those the
    /// roles let edit the group's info.
    ///
    /// # Errors
    /// [`CoreError::Refused`] for a photo too large; the upload's; the send's.
    pub async fn set_group_photo(
        &self,
        gid: [u8; 16],
        image: Option<Vec<u8>>,
    ) -> Result<(), CoreError> {
        use songbird_app_core::blob::{GROUP_PHOTO, seal_blob};
        let s = self.session()?;
        let mut body = vec![1u8];
        body.extend_from_slice(&gid);
        let photo = match &image {
            Some(image) if image.is_empty() => {
                return Err(CoreError::Invalid("that photo is empty"));
            }
            Some(image) => {
                let key: [u8; 32] = wire::random();
                let blob = seal_blob(GROUP_PHOTO, &key, image)
                    .map_err(|_| CoreError::Refused("The photo couldn't be encrypted.".into()))?;
                if blob.len() > profile::AVATAR_MAX {
                    return Err(CoreError::Refused(
                        "That photo is too large. Pick a smaller one.".into(),
                    ));
                }
                body.extend_from_slice(&blob);
                let r =
                    crate::answers::call(&s.net, "POST", "/v1/groups/avatar", Some(body)).await?;
                let v = crate::answers::ok_json(&r)?;
                let id = v
                    .get("avatar")
                    .and_then(serde_json::Value::as_str)
                    .and_then(wire::unhex_array::<32>)
                    .ok_or_else(crate::answers::incomplete)?;
                self.keep_avatar(&id, image);
                Some((id, key))
            }
            None => {
                let r =
                    crate::answers::call(&s.net, "POST", "/v1/groups/avatar", Some(body)).await?;
                if !(200..300).contains(&r.status) {
                    return Err(crate::answers::explain(r.status, &r.body));
                }
                None
            }
        };
        s.actor
            .run(move |m| Box::pin(async move { m.set_group_photo(&gid, photo).await }))
            .await??;
        self.shared().views.touch();
        Ok(())
    }

    /// A group's photo, opened; `None` when it has none (or it was replaced and this device
    /// hasn't heard yet). Fetched once and kept on this device.
    ///
    /// # Errors
    /// The fetch's, or [`CoreError::Refused`] when it doesn't open.
    pub async fn group_photo(&self, gid: [u8; 16]) -> Result<Option<Vec<u8>>, CoreError> {
        use songbird_app_core::blob::{GROUP_PHOTO, open_blob};
        let s = self.session()?;
        let Some((id, key)) = s.actor.with(move |m| m.group_photo(&gid)).await?? else {
            return Ok(None);
        };
        if let Some(kept) = self.kept_avatar(&id) {
            return Ok(Some(kept));
        }
        let mut body = vec![1u8];
        body.extend_from_slice(&gid);
        body.extend_from_slice(&id);
        let r = crate::answers::call(&s.net, "POST", "/v1/groups/avatar/fetch", Some(body)).await?;
        if r.status == 404 {
            return Ok(None);
        }
        if r.status != 200 {
            return Err(crate::answers::explain(r.status, &r.body));
        }
        let image = open_blob(GROUP_PHOTO, &key, &r.body)
            .map_err(|_| CoreError::Refused("A photo couldn't be opened.".into()))?;
        self.keep_avatar(&id, &image);
        Ok(Some(image))
    }

    /// Makes an invite link (`approval`: joins wait for an admin; `ttl_s` 0: never expires;
    /// `max_uses` 0: any).
    ///
    /// # Errors
    /// [`CoreError`].
    pub async fn create_group_link(
        &self,
        gid: [u8; 16],
        approval: bool,
        ttl_s: u64,
        max_uses: u32,
    ) -> Result<String, CoreError> {
        let s = self.session()?;
        Ok(s.actor
            .run(move |m| {
                Box::pin(async move {
                    let url = m.create_link_with(&gid, approval, ttl_s, max_uses).await?;
                    let terms = LinkTerms {
                        approval,
                        expires_ms: if ttl_s == 0 {
                            0
                        } else {
                            wire::now_ms().saturating_add(ttl_s.saturating_mul(1000))
                        },
                        max_uses,
                    };
                    kv::put(&m.store, &link_terms_key(&gid), &terms)?;
                    Ok::<_, songbird_app_core::Error>(url)
                })
            })
            .await??)
    }

    /// Revokes the group's invite link.
    ///
    /// # Errors
    /// [`CoreError`].
    pub async fn revoke_group_link(&self, gid: [u8; 16]) -> Result<(), CoreError> {
        let s = self.session()?;
        Ok(s.actor
            .run(move |m| {
                Box::pin(async move {
                    match m.group_link(&gid)? {
                        Some(url) => {
                            m.revoke_link(&gid, &url).await?;
                            kv::clear(&m.store, &link_terms_key(&gid))
                        }
                        None => Ok(()),
                    }
                })
            })
            .await??)
    }

    /// Joins a group by its link (or asks to, when it needs approval).
    ///
    /// # Errors
    /// [`CoreError`].
    pub async fn join_by_link(&self, url: String) -> Result<Found, CoreError> {
        let s = self.session()?;
        let opened = s
            .actor
            .run(move |m| Box::pin(async move { m.open_link(url.trim()).await }))
            .await??;
        Ok(match opened {
            songbird_app_core::mls::links::Opened::Joined(group) => {
                self.group_changed(group, true);
                Found::Group { group }
            }
            songbird_app_core::mls::links::Opened::Requested => Found::WaitingForApproval,
        })
    }

    /// Who asked to join by link, and when (ms).
    ///
    /// # Errors
    /// [`CoreError`].
    pub async fn join_requests(&self, gid: [u8; 16]) -> Result<Vec<([u8; 16], u64)>, CoreError> {
        let s = self.session()?;
        Ok(s.actor
            .run(move |m| Box::pin(async move { m.join_requests(&gid).await }))
            .await??)
    }

    /// Lets `account` in (or not).
    ///
    /// # Errors
    /// [`CoreError`].
    pub async fn answer_join_request(
        &self,
        gid: [u8; 16],
        account: [u8; 16],
        approve: bool,
    ) -> Result<(), CoreError> {
        let s = self.session()?;
        s.actor
            .run(move |m| {
                Box::pin(async move {
                    if approve {
                        m.approve_request(&gid, &account).await
                    } else {
                        m.decline_request(&gid, &account).await
                    }
                })
            })
            .await??;
        self.shared().views.touch();
        Ok(())
    }

    /// The group's change log, oldest first, in words.
    ///
    /// # Errors
    /// [`CoreError`].
    pub async fn change_log(&self, gid: [u8; 16]) -> Result<Vec<Change>, CoreError> {
        let s = self.session()?;
        Ok(s.actor
            .run(move |m| {
                Box::pin(async move {
                    let me = m.local().account;
                    let log = m.change_log(&gid).await?;
                    let names: Names = kv::get_or_default(&m.store, kv::key::NAMES);
                    Ok::<_, songbird_app_core::Error>(
                        log.iter()
                            .map(|c| Change {
                                at_ms: c.at_ms,
                                text: describe(&names, &me, c),
                            })
                            .collect(),
                    )
                })
            })
            .await??)
    }

    /// Reports a group (its last `messages` messages) for `reason`; the answer is how many
    /// went.
    ///
    /// # Errors
    /// [`CoreError`].
    pub async fn report_group(
        &self,
        gid: [u8; 16],
        reason: u8,
        messages: u32,
    ) -> Result<u32, CoreError> {
        let s = self.session()?;
        let n = s
            .actor
            .run(move |m| Box::pin(async move { m.report_group(&gid, reason, messages).await }))
            .await??;
        Ok(u32::try_from(n).unwrap_or(u32::MAX))
    }
}

/// The policy change as app-core takes it.
trait PolicyFrom {
    async fn set_group_policy_from(
        &mut self,
        gid: &[u8; 16],
        p: GroupPolicy,
    ) -> songbird_app_core::Result<()>;
}

impl PolicyFrom for crate::actor::Core {
    async fn set_group_policy_from(
        &mut self,
        gid: &[u8; 16],
        p: GroupPolicy,
    ) -> songbird_app_core::Result<()> {
        let role = |admins: bool| if admins { Role::Admin } else { Role::Member };
        self.set_policy(gid, |policy| {
            if !policy.is_channel() {
                policy.send = role(p.admins_send);
                policy.add = role(p.admins_add);
                policy.edit_info = role(p.admins_edit);
                policy.call = role(p.admins_call);
            }
            if p.approval {
                policy.flags |= FLAG_APPROVAL;
            } else {
                policy.flags &= !FLAG_APPROVAL;
            }
        })
        .await
    }
}
