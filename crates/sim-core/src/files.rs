//! Photos and files. The file goes to the object store first, in parts of the service's size;
//! only then does the message that points to it go. Every recipient device fetches the whole
//! file, checks every piece, and says it has it; the last one's word deletes the object
//! (`docs/PROTOCOL.md` §7). Lengths are the shared format's; the contents are never here.

use std::collections::BTreeSet;

use songbird_proto::media;

use crate::engine::settings::{FILE_RETRY_MS, FILE_TRIES, PART_SIZE};
use crate::engine::{App, Body, Chat, Engine, Target, Task};
use crate::event::Kind;

/// A file as its message points to it.
#[derive(Debug, Clone)]
pub(crate) struct File {
    /// The length the store sees: padded and sealed.
    pub(crate) sealed: u64,
    pub(crate) parts: u64,
}

/// An object in the store.
#[derive(Debug, Clone, Default)]
pub(crate) struct Object {
    pub(crate) parts: BTreeSet<u64>,
    pub(crate) whole: bool,
    pub(crate) altered: bool,
    /// Devices that haven't said they have it.
    pub(crate) due: BTreeSet<usize>,
    pub(crate) at: u64,
}

/// A message whose file still has to go up.
#[derive(Debug, Clone)]
pub(crate) struct Upload {
    pub(crate) message: usize,
    /// The devices it was written to, for a group.
    leaves: BTreeSet<usize>,
    cause: u64,
}

/// A transfer under way: one at a time on a device.
#[derive(Debug, Clone)]
pub(crate) struct Transfer {
    pub(crate) message: usize,
    pub(crate) up: bool,
    tries: u32,
    cause: u64,
}

/// A file as one device has it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Have {
    /// Going up: parts stored of all.
    Going(u64),
    /// Up, or opened here.
    Open,
    /// Coming down, or about to.
    Coming,
    /// What came was not what was sent.
    Refused,
    /// The store no longer has it.
    Gone,
}

impl Engine {
    pub(crate) fn file_of(bytes: u64) -> File {
        let sealed = media::ciphertext_len(bytes).unwrap_or(bytes);
        File {
            sealed,
            parts: sealed.div_ceil(PART_SIZE).max(1),
        }
    }

    /// Keeps the message and its file, and starts the upload.
    pub(crate) fn send_file(&mut self, d: usize, m: usize, cause: u64) {
        let leaves = match self.messages[m].to {
            Chat::Group(g) => self.devices[d]
                .disk
                .groups
                .get(&g)
                .map(|x| x.leaves.clone())
                .unwrap_or_default(),
            Chat::Direct(_) => BTreeSet::new(),
        };
        self.have(d, m, Have::Going(0));
        self.server.objects.insert(m, Object::default());
        self.devices[d].disk.uploads.push(Upload {
            message: m,
            leaves,
            cause,
        });
        self.transfer(d, cause);
    }

    fn have(&mut self, d: usize, m: usize, h: Have) {
        if let Some(r) = self.devices[d].disk.rows.get_mut(&m) {
            r.file = Some(h);
        }
    }

    /// Starts the device's next transfer, if it can: what goes up before what comes down.
    pub(crate) fn transfer(&mut self, d: usize, cause: u64) {
        let dev = &self.devices[d];
        if dev.app != App::Running || dev.pass || !dev.link.up || dev.transfer.is_some() {
            return;
        }
        if let Some(u) = dev.disk.uploads.first() {
            let (m, first) = (u.message, u.cause);
            let label = self.messages[m].alias.clone();
            let stored = self.stored_parts(m);
            let id = self.see_at(Kind::UploadStarted, d, &[first, cause], |e| {
                e.item = Some(label);
                e.n = Some(stored);
            });
            self.begin(d, m, true, id);
            return;
        }
        let next = dev
            .disk
            .rows
            .iter()
            .find(|(_, r)| r.file == Some(Have::Coming))
            .map(|(m, _)| *m);
        if let Some(m) = next {
            let label = self.messages[m].alias.clone();
            let id = self.see_at(Kind::DownloadStarted, d, &[cause], |e| e.item = Some(label));
            self.begin(d, m, false, id);
        }
    }

    fn stored_parts(&self, m: usize) -> u64 {
        // A file of one part goes in one piece: nothing of it is kept when that breaks.
        self.server
            .objects
            .get(&m)
            .map_or(0, |o| u64::try_from(o.parts.len()).unwrap_or(0))
    }

    fn begin(&mut self, d: usize, message: usize, up: bool, cause: u64) {
        self.devices[d].transfer = Some(Transfer {
            message,
            up,
            tries: 1,
            cause,
        });
        self.piece(d);
    }

    /// Times the next piece: a part up, or the whole file down.
    fn piece(&mut self, d: usize) {
        let Some(t) = self.devices[d].transfer.clone() else {
            return;
        };
        let Some(f) = self.messages[t.message].file.clone() else {
            return;
        };
        let bytes = if t.up {
            let next = self.stored_parts(t.message);
            f.sealed.saturating_sub(next * PART_SIZE).min(PART_SIZE)
        } else {
            f.sealed
        };
        let kbps = self.devices[d].link.kbps.max(1);
        let there = self.trip(d);
        let wait = bytes * 8 / kbps + 2 * self.devices[d].link.latency + there.unwrap_or(0);
        self.devices[d].transfers += 1;
        let ticket = self.devices[d].transfers;
        self.after(
            wait.max(1),
            Task::Piece {
                device: d,
                ticket,
                arrived: there.is_some(),
            },
        );
    }

    pub(crate) fn on_piece(&mut self, d: usize, ticket: u64, arrived: bool) {
        if self.devices[d].transfers != ticket {
            return;
        }
        let Some(t) = self.devices[d].transfer.clone() else {
            return;
        };
        if !arrived || !self.server.objects_up {
            self.transfer_failed(d, 0);
            return;
        }
        if t.up {
            self.part_stored(d, &t);
        } else {
            self.whole_file(d, &t);
        }
    }

    fn part_stored(&mut self, d: usize, t: &Transfer) {
        let m = t.message;
        let label = self.messages[m].alias.clone();
        let parts = self.messages[m].file.as_ref().map_or(1, |f| f.parts);
        let n = self.stored_parts(m) + 1;
        let now = self.now;
        if let Some(o) = self.server.objects.get_mut(&m) {
            o.parts.insert(n);
            o.at = now;
        }
        let id = self.serve(Kind::PartStored, d, &[t.cause], |e| {
            e.item = Some(label.clone());
            e.seq = Some(n);
            e.n = Some(parts);
        });
        self.have(d, m, Have::Going(n));
        if n < parts {
            self.piece(d);
            return;
        }
        let done = self.see_at(Kind::UploadDone, d, &[id], |e| e.item = Some(label.clone()));
        self.devices[d].transfer = None;
        self.have(d, m, Have::Open);
        let up = self.devices[d].disk.uploads.remove(0);
        let to = self.messages[m].to;
        let mut due: BTreeSet<usize> = match to {
            Chat::Direct(p) => {
                let me = self.world.devices[d].person;
                self.listed(d, p)
                    .union(&self.listed(d, me))
                    .copied()
                    .collect()
            }
            Chat::Group(_) => up.leaves.clone(),
        };
        due.remove(&d);
        if let Some(o) = self.server.objects.get_mut(&m) {
            o.whole = true;
            o.due = due;
        }
        match to {
            Chat::Direct(p) => {
                self.enqueue(
                    d,
                    Body::Message(m),
                    label,
                    to,
                    Target::Person(p),
                    true,
                    done,
                );
            }
            Chat::Group(g) => self.post_to(d, g, Body::Message(m), label, up.leaves, None, done),
        }
        self.transfer(d, done);
    }

    fn whole_file(&mut self, d: usize, t: &Transfer) {
        let m = t.message;
        let label = self.messages[m].alias.clone();
        self.devices[d].transfer = None;
        let o = self.server.objects.get(&m).cloned();
        #[cfg(feature = "planted-defects")]
        let o = o.map(|mut o| {
            o.altered &= !self.has(crate::engine::Defect::OpensAlteredFiles);
            o
        });
        let (kind, have, why) = match o {
            Some(o) if o.whole && !o.altered => (Kind::FileOpened, Have::Open, None),
            Some(o) if o.whole => (Kind::FileRefused, Have::Refused, Some("altered")),
            _ => (Kind::FileRefused, Have::Gone, Some("gone")),
        };
        self.have(d, m, have);
        let id = self.see_at(kind, d, &[t.cause], |e| {
            e.item = Some(label.clone());
            e.outcome = why.map(Into::into);
        });
        // Only a file that opened is confirmed; the last confirmation deletes the object.
        if have == Have::Open
            && let Some(o) = self.server.objects.get_mut(&m)
            && o.due.remove(&d)
            && o.due.is_empty()
        {
            self.server.objects.remove(&m);
            self.see(Kind::FileDeleted, "objects", &[id], |e| {
                e.item = Some(label);
            });
        }
        self.transfer(d, id);
    }

    /// The transfer broke. It is tried again a few times while there is a network, then at the
    /// next connection.
    pub(crate) fn transfer_failed(&mut self, d: usize, cause: u64) {
        let Some(t) = self.devices[d].transfer.clone() else {
            return;
        };
        self.devices[d].transfers += 1;
        let label = self.messages[t.message].alias.clone();
        self.see_at(Kind::TransferLost, d, &[t.cause, cause], |e| {
            e.item = Some(label);
            e.n = Some(u64::from(t.tries));
        });
        if t.tries >= FILE_TRIES || !self.devices[d].link.up || self.devices[d].app != App::Running
        {
            self.devices[d].transfer = None;
            return;
        }
        let wait = u64::from(FILE_RETRY_MS) << (t.tries - 1);
        if let Some(t) = self.devices[d].transfer.as_mut() {
            t.tries += 1;
        }
        let ticket = self.devices[d].transfers;
        self.after(wait, Task::AgainPiece { device: d, ticket });
    }

    pub(crate) fn on_again(&mut self, d: usize, ticket: u64) {
        if self.devices[d].transfers == ticket && self.devices[d].transfer.is_some() {
            self.piece(d);
        }
    }

    /// A message with a file appeared: the file is fetched by itself.
    pub(crate) fn fetch(&mut self, d: usize, m: usize, cause: u64) {
        if self.messages[m].file.is_some() {
            self.have(d, m, Have::Coming);
            self.transfer(d, cause);
        }
    }
}
