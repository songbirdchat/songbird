//! What keeps the services' state current: the views loaded when the session opens, rebuilt
//! after each change (coalesced) and every minute (mutes and statuses end, disappearing
//! messages go), the records synced while connected, and the inbox's hooks (an archived chat
//! comes back, a contact's new profile is fetched, verified private logs catch up).

use std::sync::Arc;
use std::time::Duration;

use songbird_app_core::messenger::{Received, attachments_of};
use songbird_app_core::store::MessageRow;

use crate::actor::Actor;
use crate::core::Shared;
use crate::core::{CoreError, CoreEvent};
use crate::delivery::Link;
use crate::lookup::{self, Asker, Why};
use crate::net::CoreNet;
use crate::records::{self, Records};
use crate::views::Views;
use crate::{
    chats, contacts, conversation, group_wakes, groups, kv, notify, prefs, profile, security,
};

/// How often the views are rebuilt with nothing else happening.
const TICK: Duration = Duration::from_secs(60);

/// Applies what a sync brought: settings, contacts and chat state.
pub(crate) async fn apply_synced(
    actor: &Actor,
    records: &Arc<Records>,
    net: &CoreNet,
    views: &Arc<Views>,
    keys: &[String],
) {
    if keys.iter().any(|k| k.starts_with("s/")) {
        prefs::reload(records, views).await;
    }
    if keys.iter().any(|k| k.starts_with("k/")) {
        contacts::reload(records, &views.contacts);
    }
    if keys.iter().any(|k| k.starts_with("a/")) {
        profile::adopt(actor, records, &views.profile).await;
    }
    if keys
        .iter()
        .any(|k| k.starts_with("p/") || k.starts_with("f/"))
    {
        crate::sticker_shelf::apply_synced(actor, records, net, &views.stickers, keys).await;
    }
    if keys.iter().any(|k| k.starts_with("sp/")) || records.pending_scenes.needs_retry() {
        crate::scenes::adopt(actor, records, net).await;
    }
    views.touch();
}

/// The main phone records its profile key and profile when none is recorded yet (the account's
/// first start, or one from before they were synced); a linked device waits for the sync.
async fn share_profile_once(actor: &Actor, records: &Records, views: &Views) {
    if records.get(profile::RECORD_PROFILE_KEY).is_none() {
        profile::share_key(actor, records).await;
    }
    if records.get(profile::RECORD_PROFILE).is_none() {
        profile::share(records, &views.profile.get());
    }
}

/// Loads the views for a session that just opened and starts what keeps them current.
pub(crate) async fn start(
    shared: &Arc<Shared>,
    actor: &Actor,
    net: &CoreNet,
    records: &Arc<Records>,
    primary: bool,
) {
    let views = Arc::clone(&shared.views);
    prefs::reload(records, &views).await;
    let me = actor
        .with(|m| kv::get_or_default::<profile::MyProfile>(&m.store, kv::key::PROFILE))
        .await
        .unwrap_or_default();
    views.profile.set(me);
    // Older backups could checkpoint a merged replica without updating the
    // cached profile. Reconcile from the account record even if the next
    // sync finds no changes. Legacy stores without that record keep `me`.
    profile::adopt_key(actor, records, true).await;
    profile::adopt_profile(actor, records, &views.profile).await;
    contacts::reload(records, &views.contacts);
    crate::calls_log::load(actor, &views.calls).await;
    crate::sticker_shelf::adopt(actor, records).await;
    crate::sticker_shelf::reload(actor, records, &views.stickers).await;
    if primary {
        share_profile_once(actor, records, &views).await;
    }
    if !shared.headless {
        adopt_scenes(shared, actor, records, &views, net);
        // The chat list too, before the core is ready: an app starting its core again finds
        // the chats it shows, never an empty list that says an open chat is gone.
        chats::refresh(actor, records, &views.chats).await;
    }
    views.touch();
    if shared.headless {
        // A headless pass: its notices and calls only. No views kept current, no
        // records sync and no presence (the phone isn't "online" for a pass).
        watch_calls(shared, actor, net, records, &views);
        return;
    }

    follow_private_groups(shared, actor);
    if shared.computer {
        group_wakes::look_away(shared, actor);
    }

    // The views, rebuilt after changes (coalesced) and every minute, with the security
    // notices app-core queued meanwhile.
    {
        let weak_actor = actor.downgrade();
        let weak_records = Arc::downgrade(records);
        let views = Arc::clone(&views);
        let events = shared.events.clone();
        let traffic = Arc::clone(&shared.traffic);
        shared.handle.spawn(async move {
            let mut deadline = tokio::time::Instant::now() + TICK;
            loop {
                let ticked = tokio::time::timeout_at(deadline, views.wait_dirty())
                    .await
                    .is_err()
                    || tokio::time::Instant::now() >= deadline;
                let (Some(actor), Some(records)) = (weak_actor.upgrade(), weak_records.upgrade())
                else {
                    return;
                };
                if ticked {
                    deadline = tokio::time::Instant::now() + TICK;
                    views.presence.tick(&views);
                    // Disappearing messages whose time came go now.
                    let _ = actor.with(|m| m.expire_messages().map(|_| ())).await;
                    // Delivered receipts that didn't go when their message came.
                    let _ = actor
                        .run(|m| {
                            Box::pin(async move {
                                if m.receipts_waiting().unwrap_or(false)
                                    && let Err(e) = m.flush_receipts().await
                                {
                                    log::info!("delivered receipts wait to go again: {e}");
                                }
                            })
                        })
                        .await;
                    // What crossed the network meanwhile is kept (network usage).
                    crate::usage::flush(&actor, &traffic).await;
                }
                let alerts = security::drain(&actor, &views).await;
                security::announce(&events, alerts);
                chats::refresh(&actor, &records, &views.chats).await;
                conversation::refresh(&actor, &records, &views.conversation).await;
                // A chat may have been muted, joined, left or changed.
                views.wakes.changed();
            }
        });
    }
    if let Some(key) = group_wakes::push_key(net.endpoint()) {
        group_wakes::follow(shared, actor, records, key);
    }

    follow_records(shared, actor, net, records);
    watch_calls(shared, actor, net, records, &views);
    views
        .presence
        .start(actor, net, &views.settings, views.focus.get())
        .await;
}

/// Keep the records and their views current for this session only.
fn follow_records(shared: &Shared, actor: &Actor, net: &CoreNet, records: &Arc<Records>) {
    let link = Arc::clone(&shared.link);
    let handle = shared.handle.clone();
    let weak_actor = actor.downgrade();
    let weak_records = Arc::downgrade(records);
    let synced_views = Arc::clone(&shared.views);
    let problem_views = Arc::clone(&shared.views);
    let problem_actor = actor.downgrade();
    let synced_net = net.clone();
    records.run(
        move || link.get() == Link::Connected,
        move |keys| {
            let (Some(actor), Some(records)) = (weak_actor.upgrade(), weak_records.upgrade())
            else {
                return;
            };
            let views = Arc::clone(&synced_views);
            let net = synced_net.clone();
            handle.spawn(async move { apply_synced(&actor, &records, &net, &views, &keys).await });
        },
        // Cleared by any sync that goes through, not only one that brings changes: a
        // blip's words stayed up until another device changed a setting.
        move |e| {
            if let Some(actor) = problem_actor.upgrade() {
                actor.replace(
                    &problem_views.sync_problem,
                    e.map(|e| records::explain(e).to_owned()),
                );
            }
        },
    );
}

/// The scene packs this account's records name, on a device that lacks them, and
/// the scenes set for both that a notification pass kept for the app.
fn adopt_scenes(
    shared: &Arc<Shared>,
    actor: &Actor,
    records: &Arc<Records>,
    views: &Arc<Views>,
    net: &CoreNet,
) {
    let net = net.clone();
    let weak_actor = actor.downgrade();
    let weak_records = Arc::downgrade(records);
    let views = Arc::clone(views);
    let shared2 = Arc::clone(shared);
    shared.handle.spawn(async move {
        shared2.asked().await; // a pack may have to be fetched
        drop(shared2);
        if let (Some(actor), Some(records)) = (weak_actor.upgrade(), weak_records.upgrade()) {
            crate::scenes::adopt(&actor, &records, &net).await;
            let deferred = actor.with(|m| m.take_deferred_scenes()).await;
            for (chat, by, scene) in deferred.ok().and_then(Result::ok).unwrap_or_default() {
                crate::scenes::take_shared(&actor, &records, chat, by, scene).await;
            }
            views.touch();
        }
    });
}

/// A call ringing here, and the notice it rang with.
struct Ringing {
    call: [u8; 16],
    chat: [u8; 16],
    /// Who calls, in a 1:1 call.
    peer: Option<[u8; 16]>,
    video: bool,
    title: String,
}

/// An incoming call rings as a notice (the desktop shows it; the phones' call screens
/// come from CallKit and the Android call style). It rings at once with the name this device
/// has; a caller without one is asked for meanwhile, and the notice shown again, silently,
/// when the name comes while it still rings.
fn watch_calls(
    shared: &Arc<Shared>,
    actor: &Actor,
    net: &CoreNet,
    records: &Arc<Records>,
    views: &Arc<Views>,
) {
    let mut calls = shared.call.changes();
    let events = shared.events.clone();
    // A headless pass asks for no profile (the app does).
    let asker = (!shared.headless).then(|| Asker::new(actor, net, views, &shared.events));
    let mut news = shared.events.subscribe();
    let collected = shared.collected.clone();
    let weak_actor = actor.downgrade();
    let weak_records = Arc::downgrade(records);
    let views = Arc::clone(views);
    shared.handle.spawn(async move {
        let mut ringing: Option<Ringing> = None;
        let mut recorder = crate::calls_log::Recorder::default();
        loop {
            let state = tokio::select! {
                state = calls.next() => match state {
                    Some(state) => state,
                    None => return,
                },
                event = news.recv(), if ringing.is_some() => {
                    use tokio::sync::broadcast::error::RecvError;
                    let peer = ringing.as_ref().and_then(|r| r.peer);
                    let named = match event {
                        Ok(CoreEvent::ProfileRefreshed(account)) => peer == Some(account),
                        // One of those missed may be the caller's.
                        Err(RecvError::Lagged(_)) => peer.is_some(),
                        Ok(_) => false,
                        Err(RecvError::Closed) => return,
                    };
                    if !named {
                        continue;
                    }
                    let (Some(actor), Some(records), Some(ring)) =
                        (weak_actor.upgrade(), weak_records.upgrade(), ringing.as_mut())
                    else {
                        return;
                    };
                    rename(&actor, &records, &views, ring, &events).await;
                    continue;
                }
            };
            if let Some(record) = recorder.see(state.as_ref(), chats::now_ms())
                && let Some(actor) = weak_actor.upgrade()
            {
                // A call this device held to its end goes to the others too.
                let shared = crate::calls_log::to_sync(&record);
                crate::calls_log::keep(&actor, &views.calls, record).await;
                if let Some(call) = shared {
                    crate::calls_log::tell(
                        &actor,
                        songbird_app_core::calls::HistorySync {
                            calls: vec![call],
                            ..Default::default()
                        },
                    );
                }
            }
            let incoming = state.filter(|c| c.phase == crate::calls::CallPhase::Incoming);
            let Some(call) = incoming else {
                ringing = None;
                continue;
            };
            if ringing.as_ref().is_some_and(|r| r.call == call.id) {
                continue;
            }
            let (Some(actor), Some(records)) = (weak_actor.upgrade(), weak_records.upgrade())
            else {
                return;
            };
            let Some(chat) = call.group.or(call.peer) else {
                continue;
            };
            // What was said before this call isn't about it.
            news = news.resubscribe();
            let ring = ringing.insert(Ringing {
                call: call.id,
                chat,
                peer: call.peer.filter(|_| call.group.is_none()),
                video: call.video,
                title: String::new(),
            });
            if let Some(n) =
                notify::for_call(&actor, &records, &views, &views.focus, chat, call.video).await
            {
                if let Some(c) = &collected {
                    c.keep(n.clone());
                }
                ring.title.clone_from(&n.title);
                let _ = events.send(CoreEvent::Notice(n));
            }
            // After the ring, never before it: the lookup only adds a name.
            if let (Some(asker), Some(peer)) = (&asker, ring.peer)
                && !actor
                    .with(move |m| profile::is_named(m, &peer))
                    .await
                    .unwrap_or(true)
            {
                lookup::ask(asker, peer, Why::Rings);
            }
        }
    });
}

/// Shows a ringing call's notice again, silently, if who calls has another name by now.
async fn rename(
    actor: &Actor,
    records: &Arc<Records>,
    views: &Arc<Views>,
    ring: &mut Ringing,
    events: &tokio::sync::broadcast::Sender<CoreEvent>,
) {
    if let Some(mut n) =
        notify::for_call(actor, records, views, &views.focus, ring.chat, ring.video).await
        && n.title != ring.title
    {
        n.silent = true;
        ring.title.clone_from(&n.title);
        let _ = events.send(CoreEvent::Notice(n));
    }
}

/// What the inbox does besides storing and passing events on.
#[derive(Clone)]
pub(crate) struct Hooks {
    /// A headless pass: no downloads and no profile fetches; the app does those.
    pub(crate) headless: bool,
    /// A headless pass's notices, kept as they are decided.
    pub(crate) collected: Option<Arc<crate::pass::Collected>>,
    /// Where the history from the main phone waits while it is read.
    pub(crate) history_dir: std::path::PathBuf,
    pub(crate) views: Arc<Views>,
    pub(crate) records: Arc<Records>,
    pub(crate) net: CoreNet,
    pub(crate) actor: Actor,
    pub(crate) events: tokio::sync::broadcast::Sender<CoreEvent>,
}

impl Hooks {
    /// Starts the pending file messages' uploads again (after a connect).
    pub(crate) async fn resume_uploads(&self, actor: &Actor) {
        let handle = tokio::runtime::Handle::current();
        crate::uploads::resume(&handle, actor, &self.net, &self.views).await;
    }

    /// Sync records and catch up verified groups after delivery connects.
    pub(crate) fn connected(&self) {
        self.records.schedule();
        self.views.presence.connected(self.views.focus.get());
        // The names still missing: of who wrote while the app was closed, and of lookups that
        // failed.
        let asker = self.asker();
        tokio::spawn(async move { lookup::ask_owed(&asker).await });
        let (actor, views) = (self.actor.clone(), Arc::clone(&self.views));
        tokio::spawn(async move { group_wakes::read(&actor, &views).await });
    }

    fn asker(&self) -> Asker {
        Asker::new(&self.actor, &self.net, &self.views, &self.events)
    }

    /// Something from `accounts` brought a profile key this device didn't hold: their profile
    /// opens now.
    pub(crate) fn new_profile_keys(&self, accounts: Vec<[u8; 16]>) {
        if self.headless || accounts.is_empty() {
            return;
        }
        let asker = self.asker();
        for account in accounts {
            lookup::ask(&asker, account, Why::News);
        }
    }

    /// Fetches the files of `row` the auto-download settings allow on this link, off
    /// the actor; the views show them once they are here. A photo or video is then offered to
    /// the photo library when "Save to photos" is on.
    fn auto_download(&self, row: &MessageRow) {
        let (actor, net, views, events, row) = (
            self.actor.clone(),
            self.net.clone(),
            Arc::clone(&self.views),
            self.events.clone(),
            row.clone(),
        );
        tokio::spawn(async move {
            let Ok(me) = actor.with(|m| m.local().account).await else {
                log::info!("a file isn't downloaded by itself: the core stopped");
                return;
            };
            let settings = views.settings.get();
            let wanted = crate::autoload::to_fetch(&row, &me, &settings, views.metered.get());
            if wanted.is_empty() {
                if row.author != me && !attachments_of(&row.content).is_empty() {
                    log::info!("a file waits for a tap: the auto-download settings keep it");
                }
                return;
            }
            let handle = tokio::runtime::Handle::current();
            for &idx in &wanted {
                // A network failure is tried again a few times, waiting longer each time: one
                // blip must not leave the file (and its save to photos) waiting until it's opened.
                let mut wait = AUTO_RETRY;
                let mut tries = 1;
                loop {
                    match crate::media::fetch(&handle, &actor, &net, row.author, row.id, idx).await
                    {
                        Ok(_) => break,
                        Err(CoreError::Messenger(e)) if tries < AUTO_TRIES => {
                            log::info!("a file didn't download by itself, trying again: {e}");
                            tokio::time::sleep(wait).await;
                            wait = wait.saturating_mul(2);
                            tries += 1;
                        }
                        Err(e) => {
                            log::info!("a file didn't download by itself: {e}");
                            return;
                        }
                    }
                }
            }
            views.touch();
            if settings.save_to_photos {
                save_to_photos(&actor, &events, &row, &wanted).await;
            }
        });
    }

    /// The other person set `chat`'s scene for both.
    fn scene_changed(
        &self,
        chat: [u8; 16],
        by: [u8; 16],
        scene: Option<songbird_app_core::messenger::SharedScene>,
    ) {
        let (actor, records, views) = (
            self.actor.clone(),
            Arc::clone(&self.records),
            Arc::clone(&self.views),
        );
        if self.headless {
            // A notification pass installs no pack (a live scene's video could pass its
            // memory): the app applies it when it next runs.
            tokio::spawn(async move {
                let kept = actor
                    .with(move |m| m.defer_scene(&chat, &by, scene.as_ref()))
                    .await;
                if !matches!(kept, Ok(Ok(()))) {
                    log::info!("a scene set for both wasn't kept for the app");
                }
            });
        } else {
            tokio::spawn(async move {
                crate::scenes::take_shared(&actor, &records, chat, by, scene).await;
                views.touch();
            });
        }
    }

    /// After something arrived and was stored.
    pub(crate) fn received(&self, r: &Received) {
        match r {
            // Presence changes nothing stored: no rebuild.
            Received::Presence {
                account,
                device,
                sent_at_ms,
                presence,
            } => {
                self.views
                    .presence
                    .received(*account, *device, *sent_at_ms, presence);
                return;
            }
            Received::Message(row) => {
                let keep = self.views.settings.get().keep_archived;
                chats::on_message(&self.records, keep, &row.chat);
                if !self.headless && self.views.lookups.meets(row.author) {
                    lookup::ask(&self.asker(), row.author, Why::Wrote);
                    // A chat with a new contact: presence may reach them once they share
                    // their profile key.
                    let presence = Arc::clone(&self.views.presence);
                    tokio::spawn(async move { presence.refresh().await });
                }
                if !self.headless {
                    self.auto_download(row);
                }
            }
            // Noted first, so it is still owed if the lookup fails or a notification pass took
            // the notice.
            Received::ProfileChanged { account, version } => {
                let (account, version) = (*account, *version);
                self.actor
                    .post(move |m| profile::told(m, &account, version));
                if !self.headless {
                    lookup::ask(&self.asker(), account, Why::News);
                }
            }
            // "X set messages to disappear …" in the chat.
            Received::TimerChanged { chat, by, secs } => {
                let (actor, views, chat, by, secs) = (
                    self.actor.clone(),
                    Arc::clone(&self.views),
                    *chat,
                    *by,
                    *secs,
                );
                tokio::spawn(async move {
                    let _ = actor
                        .with(move |m| security::keep_timer(m, &chat, &by, secs))
                        .await;
                    views.touch();
                });
            }
            // The other person set this chat's scene for both.
            Received::SceneChanged { chat, by, scene } => {
                self.scene_changed(*chat, *by, scene.clone());
            }
            // "They sent you a nudge" in the chat (the caller dropped it if nudges are off).
            Received::Nudge { account } => {
                let (actor, views, account) =
                    (self.actor.clone(), Arc::clone(&self.views), *account);
                tokio::spawn(async move {
                    let _ = actor
                        .with(move |m| security::keep_nudge(m, &account, false))
                        .await;
                    views.touch();
                });
            }
            _ => {}
        }
        if matches!(r, Received::Message(_) | Received::Reaction { .. }) {
            let (actor, records, views, events, r) = (
                self.actor.clone(),
                Arc::clone(&self.records),
                Arc::clone(&self.views),
                self.events.clone(),
                r.clone(),
            );
            // A pass waits for every notice being decided before it ends.
            let deciding = self
                .collected
                .as_ref()
                .map(crate::pass::Collected::deciding);
            tokio::spawn(async move {
                if let Some(n) =
                    notify::for_received(&actor, &records, &views, &views.focus, &r).await
                {
                    if let Some(d) = &deciding {
                        d.keep(n.clone());
                    }
                    let _ = events.send(CoreEvent::Notice(n));
                }
                drop(deciding);
            });
        }
        self.views.touch();
    }
}

/// How many times a file the auto-download settings allow is tried, and the first wait between
/// tries (doubled each time after).
const AUTO_TRIES: u32 = 4;
const AUTO_RETRY: Duration = Duration::from_secs(2);

/// Asks the app to save the photo or video files `idxs` of `row` to the photo library, unless
/// its chat is locked or has disappearing messages (the file must not outlive them there).
async fn save_to_photos(
    actor: &Actor,
    events: &tokio::sync::broadcast::Sender<CoreEvent>,
    row: &MessageRow,
    idxs: &[u32],
) {
    let video = match crate::autoload::kind_of(&conversation::body_of(row, false)) {
        Some(crate::autoload::Kind::Photo) => false,
        Some(crate::autoload::Kind::Video) => true,
        _ => {
            log::info!("a file isn't saved to photos: it isn't a photo or a video");
            return;
        }
    };
    let chat = row.chat;
    let Ok(kept) = actor
        .with(move |m| {
            let locked: Vec<String> = kv::get_or_default(&m.store, kv::key::LOCKED);
            !locked.contains(&crate::wire::hex(&chat)) && m.timer(&chat).unwrap_or(0) == 0
        })
        .await
    else {
        log::info!("a file isn't saved to photos: the core stopped");
        return;
    };
    if !kept {
        log::info!("a file isn't saved to photos: its chat is locked or has disappearing messages");
        return;
    }
    for &idx in idxs {
        let _ = events.send(CoreEvent::SaveToPhotos {
            author: row.author,
            id: row.id,
            idx,
            video,
        });
    }
}

/// Foreground fallback for missed or unavailable wakes. A single worker owns
/// the schedule, with no overlapping polls, per-group tasks or persisted cursors.
fn follow_private_groups(shared: &Arc<Shared>, actor: &Actor) {
    let weak = actor.downgrade();
    let views = Arc::clone(&shared.views);
    let link = Arc::clone(&shared.link);
    shared.handle.spawn(async move {
        let mut previous = None;
        loop {
            tokio::time::sleep(Duration::from_secs(2)).await;
            let Some(actor) = weak.upgrade() else { return };
            if !views.focus.get() || link.get() != Link::Connected {
                continue;
            }
            let Ok(Ok(mut ids)) = actor.with(|m| m.private_group_ids()).await else {
                continue;
            };
            if ids.is_empty() {
                continue;
            }
            if let Some(chat) = views.conversation.get().chat
                && ids.contains(&chat)
            {
                ids.retain(|&g| g != chat);
                if groups::catch_up(&actor, chat, &groups::Limit::none()).await {
                    views.touch();
                }
            }
            // Stable key order keeps a busy chat from starving quiet ones.
            let next = ids
                .iter()
                .copied()
                .filter(|g| Some(*g) > previous)
                .min()
                .or_else(|| ids.into_iter().min());
            if let Some(g) = next
                && views.focus.get()
                && link.get() == Link::Connected
            {
                previous = Some(g);
                if groups::catch_up(&actor, g, &groups::Limit::none()).await {
                    views.touch();
                }
            }
        }
    });
}
