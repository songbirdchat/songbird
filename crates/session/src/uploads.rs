//! Uploads on their way (GAP-24; the NSH app's upload ring): how far each file message's
//! files have gone, paused while there is no connection, and resumed after the next connect
//! or when the screen asks.
//!
//! A file message waits in app-core's pending media until its files are uploaded. Without a
//! connection its upload stops where it is and shows as paused; the next connection, or
//! [`Core::resume_uploads`], starts it again (from the file it stopped at: uploaded files are
//! kept).

use std::collections::HashSet;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};

use crate::actor::Actor;
use crate::core::{Core, CoreError};
use crate::net::CoreNet;
use crate::observable::Observable;
use crate::views::Views;

/// How far one file message's upload has gone.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Upload {
    /// The message (this account's).
    pub message: [u8; 16],
    /// The file going now (from 0); the ones before it are uploaded.
    pub file: u32,
    /// How many files the message has.
    pub files: u32,
    /// The bytes of this file gone so far.
    pub sent: u64,
    /// This file's bytes (encrypted and padded).
    pub size: u64,
    /// Stopped for want of a connection: it goes on after the next connect, or on
    /// [`Core::resume_uploads`].
    pub paused: bool,
}

/// The uploads now, and which are running.
#[derive(Debug)]
pub(crate) struct Uploads {
    pub(crate) list: Observable<Vec<Upload>>,
    running: Mutex<HashSet<[u8; 16]>>,
}

impl Default for Uploads {
    fn default() -> Self {
        Self {
            list: Observable::new(Vec::new()),
            running: Mutex::new(HashSet::new()),
        }
    }
}

impl Uploads {
    /// Marks `id` running; `false` when it already is.
    fn start(&self, id: [u8; 16]) -> bool {
        self.running
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .insert(id)
    }

    fn stop(&self, id: &[u8; 16]) {
        self.running
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .remove(id);
    }

    /// Shows `u`, replacing what was shown for its message.
    fn show(&self, u: Upload) {
        self.list.update(|l| {
            match l.iter_mut().find(|x| x.message == u.message) {
                Some(x) if *x == u => return false,
                Some(x) => *x = u,
                None => l.push(u),
            }
            true
        });
    }

    fn pause(&self, id: &[u8; 16]) {
        self.list
            .update(|l| match l.iter_mut().find(|x| x.message == *id) {
                Some(x) if !x.paused => {
                    x.paused = true;
                    true
                }
                _ => false,
            });
    }

    fn done(&self, id: &[u8; 16]) {
        self.list.update(|l| {
            let before = l.len();
            l.retain(|x| x.message != *id);
            l.len() != before
        });
    }

    pub(crate) fn reset(&self) {
        self.list.set(Vec::new());
    }
}

/// How many times an upload is tried before it waits for the next connect, and the first wait
/// between tries (doubled each time after).
const TRIES: u32 = 4;
const RETRY: std::time::Duration = std::time::Duration::from_secs(2);

/// Uploads pending message `id`'s files, showing how far they go, then sends it. Ends paused
/// when offline. Does nothing when `id`'s upload is already running.
pub(crate) async fn run(
    handle: &tokio::runtime::Handle,
    actor: &Actor,
    net: &CoreNet,
    views: &Arc<Views>,
    id: [u8; 16],
) -> Result<(), CoreError> {
    if !views.uploads.start(id) {
        return Ok(());
    }
    // A network failure is tried again a few times, waiting longer each time, before the
    // upload waits for the next connect: one failed request while still connected must not
    // leave the message unsent until then (D-0320).
    let mut wait = RETRY;
    let mut tries = 1;
    let out = loop {
        let out = crate::media::finish(handle, actor, net, views, id).await;
        if !matches!(out, Ok(true)) || tries >= TRIES {
            break out;
        }
        log::info!("an upload met a network failure, trying again");
        tokio::time::sleep(wait).await;
        wait = wait.saturating_mul(2);
        tries += 1;
    };
    if matches!(out, Ok(true)) {
        log::info!("an upload is paused until the next connect");
    }
    views.uploads.stop(&id);
    match &out {
        Ok(true) => views.uploads.pause(&id),
        Ok(false) | Err(_) => views.uploads.done(&id),
    }
    views.touch();
    out.map(|_| ())
}

/// What a running upload tells as its file goes: the shown state, changed once per percent.
pub(crate) fn progress(
    views: &Arc<Views>,
    id: [u8; 16],
    file: u32,
    files: u32,
    size: u64,
) -> songbird_app_core::messenger::Progress {
    views.uploads.show(Upload {
        message: id,
        file,
        files,
        sent: 0,
        size,
        paused: false,
    });
    let views = Arc::downgrade(views);
    let shown = AtomicU64::new(0);
    Arc::new(move |sent| {
        let sent = sent.min(size);
        let percent = sent.saturating_mul(100) / size.max(1);
        if percent == shown.swap(percent, Ordering::Relaxed) && sent < size {
            return;
        }
        if let Some(views) = views.upgrade() {
            views.uploads.show(Upload {
                message: id,
                file,
                files,
                sent,
                size,
                paused: false,
            });
        }
    })
}

/// Starts every pending file message's upload not running yet (after a connect).
pub(crate) async fn resume(
    handle: &tokio::runtime::Handle,
    actor: &Actor,
    net: &CoreNet,
    views: &Arc<Views>,
) {
    let Ok(Ok(pending)) = actor.with(|m| m.store.pending_media()).await else {
        return;
    };
    for id in pending {
        let (h, a, n, v) = (
            handle.clone(),
            actor.clone(),
            net.clone(),
            Arc::clone(views),
        );
        handle.spawn(async move {
            if let Err(e) = run(&h, &a, &n, &v, id).await {
                log::warn!("a file message wasn't sent: {e}");
            }
        });
    }
}

impl Core {
    /// The file messages on their way, and how far each has gone, now and from now on.
    #[must_use]
    pub fn uploads(&self) -> &Observable<Vec<Upload>> {
        &self.shared().views.uploads.list
    }

    /// Starts again every paused upload (they also start again after the next connect).
    ///
    /// # Errors
    /// [`CoreError::NoAccount`].
    pub async fn resume_uploads(&self) -> Result<(), CoreError> {
        let s = self.session()?;
        resume(&self.handle(), &s.actor, &s.net, &self.shared().views).await;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_upload_shows_once_per_percent_then_pauses_and_goes() {
        let views = Views::new();
        let id = [7; 16];
        let tell = progress(&views, id, 0, 2, 1000);
        tell(4); // under 1%: not shown again
        assert_eq!(views.uploads.list.get()[0].sent, 0);
        tell(10);
        assert_eq!(views.uploads.list.get()[0].sent, 10);
        tell(1000);
        let u = views.uploads.list.get()[0];
        assert_eq!(
            (u.sent, u.size, u.file, u.files, u.paused),
            (1000, 1000, 0, 2, false)
        );
        views.uploads.pause(&id);
        assert!(views.uploads.list.get()[0].paused);
        assert!(views.uploads.start(id));
        assert!(!views.uploads.start(id));
        views.uploads.stop(&id);
        views.uploads.done(&id);
        assert_eq!(views.uploads.list.get(), []);
    }
}
