//! The trial shapes bound with BoltFFI: each export wraps `shapes` one to one.

use std::sync::Arc;

use boltffi::{EventSubscription, data, export};

boltffi::scaffolding!();

/// A chat as the chat list shows it.
#[data]
#[derive(Clone, Debug)]
pub struct Summary {
    pub id: u64,
    pub title: String,
    pub preview: String,
    pub unread: u32,
    pub updated_ms: i64,
    pub pinned: bool,
}

impl From<shapes::Summary> for Summary {
    fn from(s: shapes::Summary) -> Self {
        Summary {
            id: s.id,
            title: s.title,
            preview: s.preview,
            unread: s.unread,
            updated_ms: s.updated_ms,
            pinned: s.pinned,
        }
    }
}

/// An empty call: the binding's own cost.
#[export]
pub fn noop() {}

/// A string there and back.
#[export]
pub fn echo(text: &str) -> String {
    text.to_owned()
}

/// A list of records out.
#[export]
pub fn chat_list(n: u32) -> Vec<Summary> {
    shapes::chat_list(n).into_iter().map(Summary::from).collect()
}

/// An async call answered on the core's runtime.
#[export]
pub async fn fetch(id: u64) -> Summary {
    shapes::fetch(id).await.into()
}

/// A frame out: Rust allocates, the platform receives `Data`.
#[export]
pub fn frame(width: u32, height: u32, seq: u32) -> Vec<u8> {
    shapes::frame(width, height, seq)
}

/// A frame in, borrowed for the call (BoltFFI passes a slice without copying it into Rust).
#[export]
pub fn submit_frame(data: &[u8]) -> u32 {
    shapes::checksum(data)
}

/// The platform trait: what only the platform can do.
#[export]
pub trait Platform: Send + Sync {
    /// Something happened that the platform shows (a notification, a sound).
    fn log_event(&self, code: u32);
    /// The vault key from the Keychain or Keystore.
    fn vault_key(&self) -> Vec<u8>;
}

/// Calls the platform `n` times with an event; returns `n`.
#[export]
pub fn drive_platform(platform: Arc<dyn Platform>, n: u32) -> u32 {
    for i in 0..n {
        platform.log_event(i);
    }
    n
}

/// Asks the platform for the vault key `n` times; returns how many answers had a key's length.
#[export]
pub fn fetch_keys(platform: Arc<dyn Platform>, n: u32) -> u32 {
    let mut ok = 0;
    for _ in 0..n {
        if platform.vault_key().len() == shapes::KEY_LEN {
            ok += 1;
        }
    }
    ok
}

/// A stream of state: chat summaries as they change.
#[export]
pub struct Feed {
    subscription: Arc<EventSubscription<Summary>>,
}

#[export]
impl Feed {
    /// A feed with a 4,096-item buffer.
    pub fn new() -> Self {
        Feed {
            subscription: Arc::new(EventSubscription::new(4096)),
        }
    }

    /// The states, as the platform's native stream.
    #[ffi_stream(item = Summary)]
    pub fn states(&self) -> Arc<EventSubscription<Summary>> {
        Arc::clone(&self.subscription)
    }

    /// Pushes `count` states from a core thread. BoltFFI's buffer drops an event when full,
    /// so the producer waits for room: the stream loses nothing and the measurement is the
    /// rate the platform receives.
    pub fn start(&self, count: u32) {
        let sub = Arc::clone(&self.subscription);
        std::thread::spawn(move || {
            for i in 0..u64::from(count) {
                let mut item = Summary::from(shapes::summary(i));
                loop {
                    if !sub.is_active() {
                        return;
                    }
                    // `push_event` takes the item; a refusal (full buffer) is retried with a
                    // copy kept here.
                    if sub.push_event(item.clone()) {
                        break;
                    }
                    std::thread::yield_now();
                    item = Summary::from(shapes::summary(i));
                }
            }
        });
    }
}

impl Default for Feed {
    fn default() -> Self {
        Self::new()
    }
}
