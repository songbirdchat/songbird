//! Group and channel administration. Private groups enroll each device
//! through a sealed Welcome and track the verified log in its own store.

use std::time::Duration;

use songbird_groups::roles::{FLAG_APPROVAL, Role};
use songbird_types::AccountId;

use crate::actor::Actor;
use crate::core::{Core, CoreError};
use crate::kv;
use crate::onboarding::Found;
use crate::profile::{self, Names};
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
    /// Only admins send. This does not change the kind of chat.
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
/// What an invite link was made with: kept by the device that made it, so the info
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

#[derive(Debug, Clone, PartialEq, Eq)]
#[allow(
    clippy::struct_excessive_bools,
    reason = "what the info screen shows and offers: independent facts, not a state machine"
)]
pub struct GroupInfo {
    /// An unlinked device still belongs to the last verified group epoch.
    pub removal_pending: bool,
    /// This account has signed devices outside the current group.
    pub missing_devices: bool,
    /// Initial invitations on this device still await acknowledgement.
    pub invitations_pending: bool,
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
    /// What that link was made with, when this device made it with them.
    pub link_terms: Option<LinkTerms>,
    /// This account may edit the info.
    pub may_edit: bool,
    /// This account may manage links.
    pub may_manage_links: bool,
    /// This account may pin messages and delete other people's for everyone (moderators and
    /// above, fixed by the protocol).
    pub may_moderate: bool,
    /// Its members send each other delivered and read receipts: groups of up to 32 people,
    /// never channels.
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

/// When reading groups must stop: a notification pass has seconds, and gives the store back at
/// once when the app wants it.
#[derive(Debug, Clone, Default)]
pub(crate) struct Limit {
    until: Option<tokio::time::Instant>,
    cut: Option<tokio::sync::watch::Receiver<bool>>,
    reads_only: bool,
}

impl Limit {
    /// The app itself: no hurry.
    pub(crate) fn none() -> Self {
        Self::default()
    }

    pub(crate) fn new(
        until: tokio::time::Instant,
        cut: &tokio::sync::watch::Receiver<bool>,
    ) -> Self {
        Self {
            until: Some(until),
            cut: Some(cut.clone()),
            reads_only: false,
        }
    }

    /// Until a moment.
    pub(crate) fn until(until: tokio::time::Instant) -> Self {
        Self {
            until: Some(until),
            ..Self::default()
        }
    }

    /// Only reads: what this device has to say to a group waits for the next time.
    pub(crate) fn reads_only() -> Self {
        Self {
            reads_only: true,
            ..Self::default()
        }
    }

    /// The same limit, and only reads ([`Self::reads_only`]).
    pub(crate) fn reading(mut self) -> Self {
        self.reads_only = true;
        self
    }

    /// Whether to stop now.
    pub(crate) fn is_reached(&self) -> bool {
        self.until.is_some_and(|t| tokio::time::Instant::now() >= t)
            || self.cut.as_ref().is_some_and(|c| *c.borrow())
    }

    /// Waits until it is time to stop.
    pub(crate) async fn reached(mut self) {
        let late = async {
            match self.until {
                Some(t) => tokio::time::sleep_until(t).await,
                None => std::future::pending().await,
            }
        };
        let cut = async {
            let told = match &mut self.cut {
                Some(c) => c.wait_for(|cut| *cut).await.is_ok(),
                None => false,
            };
            if !told {
                std::future::pending::<()>().await; // nobody could, or can any more
            }
        };
        tokio::select! {
            () = late => {}
            () = cut => {}
        }
    }
}

/// Reads what is new in `g`; answers whether there was something. Stopped at `limit`, it leaves
/// the group as a process ended at that moment would: what was read is kept, the rest is read
/// next time.
pub(crate) async fn catch_up(actor: &Actor, g: [u8; 16], limit: &Limit) -> bool {
    look(actor, g, limit).await == Look::News
}

/// What a look at one group came to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Look {
    News,
    Nothing,
    /// The server didn't answer: there may be news.
    Unread,
}

impl From<songbird_app_core::Result<bool>> for Look {
    fn from(read: songbird_app_core::Result<bool>) -> Self {
        match read {
            Ok(true) => Self::News,
            Err(songbird_app_core::Error::Network) => Self::Unread,
            Ok(false) | Err(_) => Self::Nothing,
        }
    }
}

async fn look(actor: &Actor, g: [u8; 16], limit: &Limit) -> Look {
    let limit = limit.clone();
    actor
        .run(move |m| {
            Box::pin(async move {
                if !m.has_private_group(g).unwrap_or(false) {
                    return Look::Nothing;
                }
                let reads_only = limit.reads_only;
                tokio::select! {
                    biased;
                    () = limit.reached() => Look::Nothing,
                    news = async {
                        if reads_only {
                            m.look_at_private_group(g).await
                        } else {
                            m.refresh_private_group(g).await
                        }
                    } => news.into(),
                }
            })
        })
        .await
        .unwrap_or(Look::Nothing)
}

/// The most passes over the groups after one connect.
const PASSES: usize = 32;

/// Recover locally verified invitations and follow the private logs.
pub(crate) async fn sync(actor: &Actor, limit: &Limit) -> bool {
    let ids = private_groups(actor, &[], limit).await;
    read_all(actor, ids, limit).await.0
}

/// [`sync`], which also answers whether every group could be read.
pub(crate) async fn sync_once(actor: &Actor, limit: &Limit) -> (bool, bool) {
    let ids = private_groups(actor, &[], limit).await;
    let (news, unread) = read_all(actor, ids, limit).await;
    (news, unread.is_empty())
}

/// How long after a look the groups that couldn't be read are looked at again.
const AGAIN: [Duration; 4] = [
    Duration::from_millis(500),
    Duration::from_secs(1),
    Duration::from_secs(2),
    Duration::from_secs(4),
];

/// After a push: as [`sync`], the groups in `first` before the others, because there may be no
/// time for all. A push comes once, so a group the server didn't answer for is looked at again
/// until it does, unless `enough` says that there is something to show already.
pub(crate) async fn sync_woken(
    actor: &Actor,
    first: &[[u8; 16]],
    limit: &Limit,
    enough: impl Fn() -> bool,
) -> bool {
    let ids = private_groups(actor, first, limit).await;
    read_until_answered(actor, ids, limit, enough).await.0
}

/// What a device does that nothing woke ([`crate::Core::look`]): reads the groups it is in, and
/// only reads. An invitation it holds waits for the app. Answers whether there was anything
/// new, and whether the server answered for any.
pub(crate) async fn sync_unasked(actor: &Actor, first: &[[u8; 16]], limit: &Limit) -> (bool, bool) {
    let limit = limit.clone().reading();
    let mut ids = joined(actor).await;
    first_ones_first(&mut ids, first);
    let groups = ids.len();
    let (news, unread) = read_until_answered(actor, ids, &limit, || false).await;
    (news, groups == 0 || unread.len() < groups)
}

/// Reads `ids`, and again those the server didn't answer for. Answers whether there was
/// anything new, and the groups still unread.
async fn read_until_answered(
    actor: &Actor,
    ids: Vec<[u8; 16]>,
    limit: &Limit,
    enough: impl Fn() -> bool,
) -> (bool, Vec<[u8; 16]>) {
    let (mut news, mut unread) = read_all(actor, ids, limit).await;
    for wait in AGAIN {
        if unread.is_empty() || enough() {
            break;
        }
        log::info!("{} private groups couldn't be read yet", unread.len());
        tokio::select! {
            () = limit.clone().reached() => break,
            () = tokio::time::sleep(wait) => {}
        }
        let (more, left) = read_all(actor, unread, limit).await;
        news |= more;
        unread = left;
    }
    (news, unread)
}

/// The private groups this device is in.
pub(crate) async fn joined(actor: &Actor) -> Vec<[u8; 16]> {
    let ids = actor.with(|m| m.private_group_ids()).await;
    ids.ok().and_then(Result::ok).unwrap_or_default()
}

/// `ids` with those in `first` before the others, in its order.
fn first_ones_first(ids: &mut [[u8; 16]], first: &[[u8; 16]]) {
    ids.sort_by_key(|g| first.iter().position(|f| f == g).unwrap_or(usize::MAX));
}

/// This device's private groups, those in `first` before the others.
async fn private_groups(actor: &Actor, first: &[[u8; 16]], limit: &Limit) -> Vec<[u8; 16]> {
    let l = limit.clone();
    let mut ids = actor
        .run(move |m| {
            Box::pin(async move {
                // Each invitation is taken up in one step of the store, so cutting this short
                // loses nothing.
                tokio::select! {
                    biased;
                    () = l.reached() => {}
                    _ = m.retry_private_invitations() => {}
                }
                m.private_group_ids()
            })
        })
        .await
        .ok()
        .and_then(Result::ok)
        .unwrap_or_default();
    first_ones_first(&mut ids, first);
    ids
}

/// Reads `ids` until there is nothing new; answers whether there was something, and the groups
/// that couldn't be read.
async fn read_all(actor: &Actor, mut ids: Vec<[u8; 16]>, limit: &Limit) -> (bool, Vec<[u8; 16]>) {
    // A pass reads at most 64 entries of each group. Go over those that had something new again,
    // so that a long absence is caught up now and not 64 entries at a time by the foreground poll.
    let (mut changed, mut unread) = (false, Vec::new());
    for _ in 0..PASSES {
        let mut more = Vec::new();
        for g in ids {
            // Yield the writer between groups. Failure in one group cannot
            // prevent another group from recovering after a reconnect.
            if limit.is_reached() {
                return (changed || !more.is_empty(), unread);
            }
            match look(actor, g, limit).await {
                Look::News => more.push(g),
                Look::Unread => unread.push(g),
                Look::Nothing => {}
            }
        }
        if more.is_empty() {
            break;
        }
        changed = true;
        ids = more;
    }
    (changed, unread)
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
        Kind::SettingsChanged => {
            use songbird_app_core::mls::client::LinkChange;
            match c.link_change {
                Some(LinkChange::Updated) => format!("{actor} updated the group invite link"),
                Some(LinkChange::Revoked) => format!("{actor} revoked the group invite link"),
                None => format!("{actor} changed the group's settings"),
            }
        }
        Kind::RoleChanged if c.subjects.as_slice() == [*me] => format!("{actor} changed your role"),
        Kind::RoleChanged => format!("{actor} changed {them}'s role"),
        Kind::ChannelSubscribersChanged => format!("{actor} changed the subscribers"),
        Kind::DeviceJoined => format!("{actor} added a device"),
        Kind::Unspecified => format!("{actor} changed the group"),
    }
}

fn creation_error(error: songbird_app_core::Error) -> CoreError {
    if matches!(error, songbird_app_core::Error::Server(429)) {
        CoreError::Refused(
            "Too many groups, channels or Spaces created. Wait a few minutes and try again.".into(),
        )
    } else {
        CoreError::Messenger(error)
    }
}

fn check_title(title: &str) -> Result<String, CoreError> {
    let t = title.trim().to_owned();
    if t.is_empty() || t.chars().count() > MAX_TITLE_CHARS {
        return Err(CoreError::Invalid("a group's name is 1 to 100 characters"));
    }
    Ok(t)
}

/// A local preview. The proposed group name has not been verified yet.
pub struct GroupKeyReview {
    pub token: String,
    pub title: String,
    pub sender: String,
    pub invitation: bool,
    pub applicant: bool,
    pub accounts: Vec<[u8; 16]>,
    pub outgoing: bool,
    pub preview: String,
    pub recipients: Vec<String>,
}
impl std::fmt::Debug for GroupKeyReview {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("GroupKeyReview(..)")
    }
}

fn reviews(m: &crate::actor::Core) -> songbird_app_core::Result<Vec<GroupKeyReview>> {
    let locked: Vec<String> = kv::get_or_default(&m.store, kv::key::LOCKED);
    let names = profile::people(m);
    let mut list: Vec<_> = m
        .private_key_reviews()?
        .into_iter()
        .filter(|r| {
            !locked.contains(&wire::hex(&r.group))
                && !locked.contains(&wire::hex(&r.sender))
                && !r.accounts.iter().any(|a| locked.contains(&wire::hex(a)))
        })
        .map(|r| GroupKeyReview {
            token: r.token,
            title: r.title,
            sender: profile::display_name(&names, &r.sender),
            invitation: r.invitation,
            applicant: r.applicant,
            accounts: r.accounts,
            outgoing: false,
            preview: String::new(),
            recipients: vec![],
        })
        .collect();
    for r in m.private_send_reviews()? {
        if locked.contains(&wire::hex(&r.group))
            || r.recipients
                .iter()
                .any(|(a, _)| locked.contains(&wire::hex(a)))
        {
            continue;
        }
        list.push(GroupKeyReview {
            token: r.token,
            title: r.title,
            sender: String::new(),
            invitation: false,
            applicant: false,
            accounts: vec![],
            outgoing: true,
            preview: r.preview,
            recipients: r
                .recipients
                .iter()
                .map(|(a, d)| {
                    format!(
                        "{} · {} / {}",
                        profile::display_name(&names, a),
                        wire::hex(a),
                        wire::hex(d)
                    )
                })
                .collect(),
        });
    }
    Ok(list)
}

/// The way back into a group whose messages this device missed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WayBack {
    /// A message asking to be added again is ready in the chat with this person. It is sent
    /// only by the user.
    Ask {
        /// Who can do it.
        account: [u8; 16],
        /// Their name.
        name: String,
    },
    /// This account's other device can do it: its own entry in the member list, "Add again".
    OtherDevice,
    /// Nobody can: a new group is needed.
    NewGroup,
}

/// The note a returning member can send, `title` being the group's.
fn asking(title: &str) -> String {
    format!(
        "Hi, I was away for more than 30 days and can’t read new messages in “{title}”. Could \
         you add me again? Open the group’s info, tap my name and choose “Add again”."
    )
}

fn way_back(m: &crate::actor::Core, gid: [u8; 16]) -> songbird_app_core::Result<WayBack> {
    let me = m.local().account;
    let helpers = m.private_helpers(gid)?;
    let people: Vec<[u8; 16]> = helpers.iter().copied().filter(|a| *a != me).collect();
    // Someone this account already talks to, else whoever has the most say.
    let known: Vec<[u8; 16]> = m.store.chats()?.into_iter().map(|c| c.id).collect();
    let account = people
        .iter()
        .find(|a| known.contains(a))
        .or(people.first())
        .copied();
    Ok(match account {
        Some(account) => WayBack::Ask {
            account,
            name: profile::display_name(&profile::people(m), &account),
        },
        None if helpers.contains(&me) => WayBack::OtherDevice,
        None => WayBack::NewGroup,
    })
}

impl Core {
    /// How to get back into a group this device missed messages of.
    ///
    /// # Errors
    /// [`CoreError`].
    pub async fn way_back(&self, gid: [u8; 16]) -> Result<WayBack, CoreError> {
        Ok(self
            .session()?
            .actor
            .with(move |m| way_back(m, gid))
            .await??)
    }

    /// [`Self::way_back`], with a note ready to send in the chat with whoever can help. An
    /// unsent draft there is kept, and the note is not added twice.
    ///
    /// # Errors
    /// [`CoreError`].
    pub async fn ask_to_return(&self, gid: [u8; 16]) -> Result<WayBack, CoreError> {
        let s = self.session()?;
        let way = s
            .actor
            .with(move |m| -> songbird_app_core::Result<WayBack> {
                let way = way_back(m, gid)?;
                if let WayBack::Ask { account, .. } = &way {
                    let note = asking(&m.group_title(&gid)?);
                    let drafts: std::collections::HashMap<String, String> =
                        kv::get_or_default(&m.store, kv::key::DRAFTS);
                    let draft = match drafts.get(&wire::hex(account)) {
                        Some(old) if old.contains(&note) => old.clone(),
                        Some(old) => format!("{old}\n{note}"),
                        None => note,
                    };
                    crate::chats::save_draft(m, *account, draft)?;
                }
                Ok(way)
            })
            .await??;
        self.shared().views.touch();
        Ok(way)
    }

    /// Takes a member out and invites them again with fresh keys: for someone who was away for
    /// more than 30 days. For this account it does so with its other devices. If this device
    /// stops half-way, it finishes when it runs again.
    ///
    /// # Errors
    /// [`CoreError`].
    pub async fn add_again(&self, gid: [u8; 16], account: [u8; 16]) -> Result<(), CoreError> {
        let s = self.session()?;
        let done = s
            .actor
            .run(move |m| Box::pin(async move { m.add_again(gid, account).await }))
            .await?;
        self.shared().views.touch();
        Ok(done?)
    }

    /// Inspect pending invitations and additions without contacting the directory.
    ///
    /// # Errors
    /// The session or its encrypted store is unavailable.
    pub async fn group_key_reviews(&self) -> Result<Vec<GroupKeyReview>, CoreError> {
        Ok(self.session()?.actor.with(|m| reviews(m)).await??)
    }

    /// Fetch only the exact batch approved on the review screen.
    ///
    /// # Errors
    /// A stale request, failed verification or a directory error.
    pub async fn request_group_keys(&self, token: String) -> Result<(), CoreError> {
        let session = self.session()?;
        let result = session
            .actor
            .run(move |m| {
                Box::pin(async move {
                    if !reviews(m)?.iter().any(|r| !r.outgoing && r.token == token) {
                        return Err(songbird_app_core::Error::Verify);
                    }
                    m.request_private_keys(&token).await
                })
            })
            .await?;
        self.shared().views.touch();
        Ok(result?)
    }

    /// Apply a decision only to the same visible message and devices.
    ///
    /// # Errors
    /// The group is locked, the request changed, or the log is unavailable.
    pub async fn decide_group_send(&self, token: String, send: bool) -> Result<(), CoreError> {
        let session = self.session()?;
        let result = session
            .actor
            .run(move |m| {
                Box::pin(async move {
                    if !reviews(m)?.iter().any(|r| r.outgoing && r.token == token) {
                        return Err(songbird_app_core::Error::Verify);
                    }
                    let r = m
                        .private_send_reviews()?
                        .into_iter()
                        .find(|r| r.token == token)
                        .ok_or(songbird_app_core::Error::Verify)?;
                    m.decide_private_send(r.group, &token, send).await
                })
            })
            .await?;
        self.shared().views.touch();
        if let Some(id) = result? {
            self.upload_and_send(vec![id])?;
        }
        Ok(())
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
        let gid = wire::random::<16>();
        s.actor
            .run(move |m| {
                Box::pin(async move { m.create_private_group(gid, &title, &members).await })
            })
            .await?
            .map_err(creation_error)?;
        self.shared().views.touch();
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
            .await?
            .map_err(creation_error)?;
        self.shared().views.touch();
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
            .await?
            .map_err(creation_error)?;
        self.shared().views.touch();
        Ok(cid)
    }

    /// Puts a group this account admins into a community it admins.
    ///
    /// # Errors
    /// [`CoreError`].
    pub async fn community_add_group(&self, cid: [u8; 16], gid: [u8; 16]) -> Result<(), CoreError> {
        let s = self.session()?;
        s.actor
            .run(move |m| Box::pin(async move { m.community_add_group(&cid, &gid).await }))
            .await??;
        self.shared().views.touch();
        Ok(())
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
            .run(move |m| Box::pin(async move { m.community_groups(&cid) }))
            .await??)
    }

    /// Request removal from the exact set shown at confirmation, with announcements last.
    /// Preflight the entire selection before queueing anything. Separate private logs
    /// cannot commit atomically, and each admin still has to process the departure.
    ///
    /// # Errors
    /// Refuses a stale selection, a locked or owned group, or an unfinished removal.
    pub async fn request_space_exit(
        &self,
        space: [u8; 16],
        mut confirmed: Vec<[u8; 16]>,
    ) -> Result<(), CoreError> {
        let s = self.session()?;
        s.actor
            .run(move |m| {
                Box::pin(async move {
                    let Some(mut groups) = m.community_groups(&space)? else {
                        return Err(CoreError::Invalid("open the space again"));
                    };
                    groups.sort_unstable();
                    confirmed.sort_unstable();
                    if groups != confirmed {
                        return Err(CoreError::Invalid(
                            "review all linked groups before leaving",
                        ));
                    }
                    groups.push(space);
                    let me = AccountId::from_bytes(m.local().account);
                    let locked = crate::chats::locked(m)?;
                    for g in &groups {
                        if locked.contains(&wire::hex(g)) || m.private_removal_pending(*g)? {
                            return Err(CoreError::Invalid(
                                "unlock all linked chats and finish pending removals first",
                            ));
                        }
                        if m.group_roles(g)?.role(&me) == Role::Owner {
                            return Err(CoreError::Invalid(
                                "you cannot leave while you own the space or a linked group",
                            ));
                        }
                    }
                    for g in &groups {
                        if m.leave_group(g).await.is_err() {
                            return Err(CoreError::Invalid(
                                "check membership before retrying. Some requests may have been sent",
                            ));
                        }
                    }
                    Ok::<_, CoreError>(())
                })
            })
            .await??;
        self.shared().views.touch();
        Ok(())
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
                let names = profile::people(m);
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
                // Nothing can be changed with keys the group may no longer use.
                let current = !crate::conversation::missed(m, gid)?;
                let removal_pending = m.private_removal_pending(gid)?;
                let missing_devices = if !removal_pending && m.has_private_group(gid)? {
                    let devices = m.group_devices(&gid)?;
                    m.store
                        .devices(&me)?
                        .iter()
                        .any(|(d, _)| !devices.contains(d))
                } else {
                    false
                };
                Ok::<_, songbird_app_core::Error>(GroupInfo {
                    removal_pending,
                    missing_devices,
                    invitations_pending: m.private_invitations_pending(gid)?,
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
                        .group_link_limits(&gid)?
                        .map(|(expires_ms, max, approval)| LinkTerms {
                            expires_ms,
                            approval,
                            max_uses: if max == u32::MAX { 0 } else { max },
                        }),
                    link: if p.is_space() && !roles.may_manage_links(&my) {
                        None
                    } else {
                        m.group_link(&gid)?
                    },
                    may_edit: current && roles.may_edit_info(&my),
                    may_manage_links: current && roles.may_manage_links(&my),
                    may_moderate: current && roles.may_delete_others(&my),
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
        self.shared().views.touch();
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

    /// Encrypt the photo as an attachment and send its pointer inside the group.
    pub async fn set_group_photo(
        &self,
        gid: [u8; 16],
        image: Option<Vec<u8>>,
    ) -> Result<(), CoreError> {
        if let Some(bytes) = &image {
            if bytes.is_empty() {
                return Err(CoreError::Invalid("that photo is empty"));
            }
            if bytes.len() > songbird_app_core::mls::links::MAX_PHOTO {
                return Err(CoreError::Refused(
                    "That photo is too large. Pick a smaller one.".into(),
                ));
            }
        }
        self.session()?
            .actor
            .run(move |m| Box::pin(async move { m.set_group_photo(&gid, image.as_deref()).await }))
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
        Ok(self
            .session()?
            .actor
            .run(move |m| Box::pin(async move { m.group_photo(&gid).await }))
            .await??)
    }

    /// Makes an invite link with optional admin approval. For private groups
    /// a zero lifetime selects one year. Zero uses means no user-specified limit.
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
                Box::pin(async move { m.create_link_with(&gid, approval, ttl_s, max_uses).await })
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
                        Some(url) => m.revoke_link(&gid, &url).await,
                        None => Ok(()),
                    }
                })
            })
            .await??)
    }

    /// Request admission. The group appears only after verifying its Welcome.
    ///
    /// # Errors
    /// [`CoreError`].
    pub async fn join_by_link(&self, url: String) -> Result<Found, CoreError> {
        self.session()?
            .actor
            .run(move |m| Box::pin(async move { m.open_link(&url).await }))
            .await??;
        Ok(Found::WaitingForApproval)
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
                    let log = m.change_log(&gid)?;
                    let names = profile::people(m);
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
                policy.send = role(p.admins_send || policy.is_space());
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
