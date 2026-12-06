//! A phone (or desktop) with no screen, for the stack tests.
#![allow(dead_code, reason = "each test uses some of it")]

use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use songbird_session::{
    Account, ChatItem, Config, Core, CoreEvent, Endpoint, Lifecycle, Link, MessageBody,
    MessageItem, Received,
};
use tokio::sync::broadcast;
use tokio::time::timeout;

use super::{Keychain, random_key, until};

/// A phone with no screen: a core, its events, and where it keeps its data.
pub struct Phone {
    pub name: &'static str,
    pub core: Core,
    pub events: broadcast::Receiver<CoreEvent>,
    _dir: PathBuf,
}

impl Phone {
    pub async fn start(name: &'static str, dir: PathBuf, endpoint: &Endpoint) -> Self {
        let core = Core::start(
            Arc::new(Keychain(random_key())),
            Config {
                data_dir: dir.clone(),
                endpoint: endpoint.clone(),
                media: None,
            },
        )
        .unwrap();
        let events = core.events();
        let state = until(&mut core.lifecycle().changes(), 20, |s| {
            (*s != Lifecycle::Starting).then(|| s.clone())
        })
        .await;
        assert_eq!(state, Lifecycle::Ready, "{name} didn't start");
        Self {
            name,
            core,
            events,
            _dir: dir,
        }
    }

    /// Registers with `username`, then waits for its keys and its connection.
    pub async fn register(&mut self, username: &str) -> Account {
        let account = self
            .core
            .register_with_username(None, username.into())
            .await
            .unwrap();
        self.event(30, |e| (*e == CoreEvent::Published).then_some(()))
            .await;
        until(&mut self.core.link().changes(), 30, |l| {
            (*l == Link::Connected).then_some(())
        })
        .await;
        account
    }

    /// The next event `pick` takes, within `secs`.
    pub async fn event<T>(
        &mut self,
        secs: u64,
        mut pick: impl FnMut(&CoreEvent) -> Option<T>,
    ) -> T {
        let name = self.name;
        timeout(Duration::from_secs(secs), async {
            loop {
                match self.events.recv().await {
                    Ok(e) => {
                        if let Some(t) = pick(&e) {
                            return t;
                        }
                    }
                    Err(broadcast::error::RecvError::Lagged(_)) => {}
                    Err(broadcast::error::RecvError::Closed) => panic!("{name}'s core stopped"),
                }
            }
        })
        .await
        .unwrap_or_else(|_| panic!("{name} waited {secs} s for an event"))
    }

    /// Waits for a message from `from` and answers its id.
    pub async fn receives(&mut self, from: [u8; 16]) -> [u8; 16] {
        self.event(30, |e| match e {
            CoreEvent::Received(Received::Message(m)) if m.author == from => Some(m.id),
            _ => None,
        })
        .await
    }

    /// The chat list once `pick` takes it.
    pub async fn chats_until<R>(&self, pick: impl FnMut(&Vec<ChatItem>) -> Option<R>) -> R {
        until(&mut self.core.chats().changes(), 30, pick).await
    }

    /// The open conversation once `pick` takes its messages.
    pub async fn conversation_until<R>(
        &self,
        mut pick: impl FnMut(&[MessageItem]) -> Option<R>,
    ) -> R {
        until(&mut self.core.conversation().changes(), 30, |c| {
            pick(&c.messages)
        })
        .await
    }
}

pub fn text(m: &MessageItem) -> &str {
    match &m.body {
        MessageBody::Text { text, .. } => text,
        _ => "",
    }
}
