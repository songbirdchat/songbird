//! The trial shapes bound with UniFFI: each export wraps `shapes` one to one.
//!
//! UniFFI has no stream type; a stream of state is a callback interface the core calls with
//! each state (the way Element X binds matrix-rust-sdk's listeners).

use std::sync::Arc;

uniffi::setup_scaffolding!();

/// A chat as the chat list shows it.
#[derive(Clone, Debug, uniffi::Record)]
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
#[uniffi::export]
pub fn noop() {}

/// A string there and back.
#[uniffi::export]
pub fn echo(text: String) -> String {
    text
}

/// A list of records out.
#[uniffi::export]
pub fn chat_list(n: u32) -> Vec<Summary> {
    shapes::chat_list(n).into_iter().map(Summary::from).collect()
}

/// An async call answered on the core's runtime.
#[uniffi::export]
pub async fn fetch(id: u64) -> Summary {
    shapes::fetch(id).await.into()
}

/// A frame out.
#[uniffi::export]
pub fn frame(width: u32, height: u32, seq: u32) -> Vec<u8> {
    shapes::frame(width, height, seq)
}

/// A frame in (UniFFI takes byte buffers owned).
#[uniffi::export]
pub fn submit_frame(data: Vec<u8>) -> u32 {
    shapes::checksum(&data)
}

/// The platform trait: what only the platform can do.
#[uniffi::export(with_foreign)]
pub trait Platform: Send + Sync {
    /// Something happened that the platform shows.
    fn log_event(&self, code: u32);
    /// The vault key from the Keychain or Keystore.
    fn vault_key(&self) -> Vec<u8>;
}

/// Calls the platform `n` times with an event; returns `n`.
#[uniffi::export]
pub fn drive_platform(platform: Arc<dyn Platform>, n: u32) -> u32 {
    for i in 0..n {
        platform.log_event(i);
    }
    n
}

/// Asks the platform for the vault key `n` times; returns how many answers had a key's length.
#[uniffi::export]
pub fn fetch_keys(platform: Arc<dyn Platform>, n: u32) -> u32 {
    let mut ok = 0;
    for _ in 0..n {
        if platform.vault_key().len() == shapes::KEY_LEN {
            ok += 1;
        }
    }
    ok
}

/// Where a stream of state goes: the platform's listener.
#[uniffi::export(with_foreign)]
pub trait StateListener: Send + Sync {
    fn on_state(&self, state: Summary);
}

/// A stream of state: chat summaries as they change, pushed to a listener.
#[derive(uniffi::Object)]
pub struct Feed;

#[uniffi::export]
impl Feed {
    #[uniffi::constructor]
    pub fn new() -> Arc<Self> {
        Arc::new(Feed)
    }

    /// Pushes `count` states to `listener` from a core thread.
    pub fn start(&self, listener: Arc<dyn StateListener>, count: u32) {
        std::thread::spawn(move || {
            for i in 0..u64::from(count) {
                listener.on_state(shapes::summary(i).into());
            }
        });
    }
}
