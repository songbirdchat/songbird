//! Choosing where backups go (BK-3): the destinations, one chosen, the ones not ready yet
//! with the core's reason (GAP-7), and what a destination needs (a folder, a Nextcloud
//! sign-in, an S3 bucket). The wizard, Back up to and Restore all choose with it.

use gpui_kit::component::input::{InputEvent, InputState};
use gpui_kit::{
    App, Context, Entity, PathPromptOptions, Role, SharedString, Subscription, Window, div,
    prelude::*,
};
use songbird_session::{BackupConfig, BackupDestination};

use super::parts::{destinations, glyph, label, note};
use crate::design::{INSET_TILE, button, card, group, labelled_field, look, row, small};

/// One text a destination needs.
#[derive(Clone, Copy)]
enum Slot {
    NextcloudUrl,
    NextcloudUser,
    NextcloudPassword,
    S3Endpoint,
    S3Bucket,
    S3Key,
    S3Secret,
    S3Region,
}

impl Slot {
    const ALL: [Self; 8] = [
        Self::NextcloudUrl,
        Self::NextcloudUser,
        Self::NextcloudPassword,
        Self::S3Endpoint,
        Self::S3Bucket,
        Self::S3Key,
        Self::S3Secret,
        Self::S3Region,
    ];

    fn placeholder(self) -> &'static str {
        match self {
            Self::NextcloudUrl => "https://cloud.example.org",
            Self::NextcloudUser => "Nextcloud username",
            Self::NextcloudPassword => "App password",
            Self::S3Endpoint => "https://s3.example.com",
            Self::S3Bucket => "my-songbird-backups",
            Self::S3Key => "Access key ID",
            Self::S3Secret => "Secret access key",
            Self::S3Region => "us-east-1",
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::NextcloudUrl => "Server URL",
            Self::NextcloudUser => "Username",
            Self::NextcloudPassword => "App password",
            Self::S3Endpoint => "Endpoint",
            Self::S3Bucket => "Bucket",
            Self::S3Key => "Access key ID",
            Self::S3Secret => "Secret access key",
            Self::S3Region => "Region",
        }
    }

    fn help(self) -> Option<&'static str> {
        match self {
            Self::NextcloudUrl => {
                Some("Your Nextcloud's address. Backups go in a Songbird folder there.")
            }
            Self::NextcloudPassword => {
                Some("Make one in Nextcloud under Settings → Security. It stays on this device.")
            }
            Self::S3Secret => {
                Some("It stays on this device. Give the key access to this bucket only.")
            }
            Self::S3Region => Some("Leave empty unless your provider needs one."),
            _ => None,
        }
    }

    fn secret(self) -> bool {
        matches!(self, Self::NextcloudPassword | Self::S3Secret)
    }

    fn slot(self, config: &mut BackupConfig) -> &mut String {
        match self {
            Self::NextcloudUrl => &mut config.nextcloud.url,
            Self::NextcloudUser => &mut config.nextcloud.user,
            Self::NextcloudPassword => &mut config.nextcloud.password,
            Self::S3Endpoint => &mut config.s3.endpoint,
            Self::S3Bucket => &mut config.s3.bucket,
            Self::S3Key => &mut config.s3.access_key,
            Self::S3Secret => &mut config.s3.secret_key,
            Self::S3Region => &mut config.s3.region,
        }
    }
}

/// The destinations and what the chosen one needs, over a draft of the backup settings.
pub struct Places {
    /// The draft: the chosen destination and its sign-in.
    pub config: BackupConfig,
    /// What the rows' ids start with, so two choosers never share one.
    key: &'static str,
    fields: Vec<(Slot, Entity<InputState>)>,
    _subscriptions: Vec<Subscription>,
}

impl Places {
    pub fn new(
        key: &'static str,
        config: BackupConfig,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut draft = config.clone();
        let mut fields = Vec::new();
        let mut subscriptions = Vec::new();
        for slot in Slot::ALL {
            let value = slot.slot(&mut draft).clone();
            let field = cx.new(|cx| {
                InputState::new(window, cx)
                    .placeholder(slot.placeholder())
                    .masked(slot.secret())
                    .default_value(value)
            });
            subscriptions.push(cx.subscribe_in(
                &field,
                window,
                move |this: &mut Self, field, event: &InputEvent, _, cx| {
                    if matches!(event, InputEvent::Change) {
                        *slot.slot(&mut this.config) = field.read(cx).value().trim().to_owned();
                        cx.notify();
                    }
                },
            ));
            fields.push((slot, field));
        }
        Self {
            config,
            key,
            fields,
            _subscriptions: subscriptions,
        }
    }

    /// Whether the chosen destination has what it needs. The core checks the rest when the
    /// settings are kept (an address that isn't https, a bucket's name).
    pub fn ready(&self) -> bool {
        let c = &self.config;
        match c.destination {
            BackupDestination::Nextcloud => {
                !c.nextcloud.url.is_empty()
                    && !c.nextcloud.user.is_empty()
                    && !c.nextcloud.password.is_empty()
            }
            BackupDestination::S3 => {
                !c.s3.endpoint.is_empty()
                    && !c.s3.bucket.is_empty()
                    && !c.s3.access_key.is_empty()
                    && !c.s3.secret_key.is_empty()
            }
            d => d.available(),
        }
    }

    fn choose(&mut self, d: BackupDestination, cx: &mut Context<Self>) {
        self.config.destination = d;
        if self.config.second == Some(d) {
            self.config.second = None;
        }
        cx.notify();
    }

    /// Asks the system for the folder an encrypted file goes to.
    fn pick_folder(&mut self, cx: &mut Context<Self>) {
        let answer = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some("Choose".into()),
        });
        cx.spawn(async move |this, cx| {
            if let Ok(Ok(Some(paths))) = answer.await
                && let Some(path) = paths.into_iter().next()
            {
                let _gone = this.update(cx, |this, cx| {
                    this.config.folder = path.to_string_lossy().into_owned();
                    cx.notify();
                });
            }
        })
        .detach();
    }
}

/// How the folder reads: its path, or Songbird's own.
pub fn folder_words(folder: &str) -> String {
    if folder.is_empty() {
        "Songbird's own folder on this computer".to_owned()
    } else {
        folder.to_owned()
    }
}

impl Render for Places {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let l = look(window, cx);
        let chosen = self.config.destination;
        let key = self.key;
        let all = destinations();
        let rows = all.iter().map(|&d| {
            let ready = d.available();
            let mut r = row(SharedString::from(format!("{key}-{}", label(d))), label(d))
                .tile(glyph(d))
                .subtitle(note(d))
                .disabled(!ready);
            if ready {
                r = r
                    .radio(chosen == d)
                    .on_click(cx.listener(move |this, _, _, cx| this.choose(d, cx)));
            }
            r.into_any_element()
        });
        let list = div()
            .id(SharedString::from(format!("{key}-places")))
            .role(Role::RadioGroup)
            .aria_label("Where backups go")
            .child(group(rows, INSET_TILE, l));
        let extra = match chosen {
            BackupDestination::Folder => Some(
                card(l)
                    .mx_4()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(small("Folder", l))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_3()
                            .child(
                                div()
                                    .flex_1()
                                    .min_w_0()
                                    .child(small(folder_words(&self.config.folder), l)),
                            )
                            .child(
                                button(
                                    SharedString::from(format!("{key}-folder")),
                                    "Choose folder…",
                                )
                                .outline()
                                .small()
                                .on_click(cx.listener(|this, _, _, cx| this.pick_folder(cx))),
                            ),
                    )
                    .into_any_element(),
            ),
            BackupDestination::Nextcloud | BackupDestination::S3 => {
                let nextcloud = chosen == BackupDestination::Nextcloud;
                let shown = self.fields.iter().filter(|(slot, _)| {
                    nextcloud
                        == matches!(
                            slot,
                            Slot::NextcloudUrl | Slot::NextcloudUser | Slot::NextcloudPassword
                        )
                });
                Some(
                    card(l)
                        .mx_4()
                        .flex()
                        .flex_col()
                        .gap_3()
                        .children(shown.map(|(slot, field)| {
                            labelled_field(
                                field,
                                slot.label(),
                                slot.help().map(SharedString::from),
                                None,
                                l,
                            )
                        }))
                        .into_any_element(),
                )
            }
            _ => None,
        };
        div().flex().flex_col().gap_3().child(list).children(extra)
    }
}

/// Keeps the parent drawn as the draft changes.
pub fn watch<V: 'static>(places: &Entity<Places>, cx: &mut Context<V>) -> Subscription {
    cx.observe(places, |_, _, cx| cx.notify())
}

/// The draft's settings, for the core.
pub fn draft(places: &Entity<Places>, cx: &App) -> BackupConfig {
    places.read(cx).config.clone()
}
