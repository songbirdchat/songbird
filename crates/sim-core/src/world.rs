//! Who is in a simulated world: people, their devices and their chats. All fictional.

use serde::{Deserialize, Serialize};

/// What a device is; it decides how the app reconnects (see [`Platform::restarts_client`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Platform {
    /// An iPhone.
    Iphone,
    /// An Android phone.
    Android,
    /// A laptop.
    Laptop,
    /// A desktop computer.
    Desktop,
}

impl Platform {
    /// Whether the app starts a new delivery client when the network comes back. The phones do
    /// (`AppModel.swift`'s path monitor and `AppModel.kt`'s `onAvailable` call `Core::reconnect`),
    /// so they resume from 0 and drop repeats by message ID; the desktop app keeps its client,
    /// whose next `Auth` repeats its last ACK.
    #[must_use]
    pub const fn restarts_client(self) -> bool {
        matches!(self, Self::Iphone | Self::Android)
    }

    /// Whether Apple or Google wakes it: the desktop app leaves no push address.
    #[must_use]
    pub const fn is_woken_by_push(self) -> bool {
        matches!(self, Self::Iphone | Self::Android)
    }
}

/// A person (one account).
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Person {
    /// `mara`.
    pub alias: String,
    /// `Mara`.
    pub name: String,
    /// Indices of their devices.
    pub devices: Vec<usize>,
}

/// A device.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct DeviceSpec {
    /// `mara.phone`.
    pub alias: String,
    /// Its person.
    pub person: usize,
    /// What it is.
    pub platform: Platform,
    /// Not linked to its person's account yet: a new laptop, still in its box.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub spare: bool,
}

/// A group chat.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct GroupSpec {
    /// `platform-six`.
    pub alias: String,
    /// Its members at the start; the first is its owner.
    pub members: Vec<usize>,
    /// Only its owner writes there. The others read, and may ask the owner to take a device out.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub admins_write: bool,
}

/// A starting world.
#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct World {
    /// Its preset name.
    pub preset: String,
    /// People.
    pub people: Vec<Person>,
    /// Devices.
    pub devices: Vec<DeviceSpec>,
    /// Groups.
    pub groups: Vec<GroupSpec>,
}

/// The largest crowd a scenario may ask for (the group cap's 1,024 devices).
pub const MAX_CROWD: usize = 1_024;

/// Someone to add: alias, name, and their devices.
type Cast<'a> = (&'a str, &'a str, &'a [(&'a str, Platform)]);

impl World {
    /// The presets: `two-connected-phones`, `linked-pair`, `platform-six`, `new-laptop` (the
    /// same friends, and a laptop Lia hasn't linked yet), `notice-board` (where only Mara writes)
    /// and `crowd-N`.
    #[must_use]
    pub fn preset(name: &str) -> Option<Self> {
        use Platform::{Android, Desktop, Iphone, Laptop};
        match name {
            "two-connected-phones" => Some(Self::build(
                name,
                &[
                    ("mara", "Mara", &[("phone", Iphone)]),
                    ("lia", "Lia", &[("phone", Android)]),
                ],
                &[],
            )),
            "linked-pair" => Some(Self::build(
                name,
                &[
                    ("mara", "Mara", &[("phone", Iphone), ("laptop", Laptop)]),
                    ("noa", "Noa", &[("phone", Iphone), ("desktop", Desktop)]),
                ],
                &[],
            )),
            "platform-six" => Some(Self::build(
                name,
                &[
                    ("mara", "Mara", &[("phone", Iphone), ("laptop", Laptop)]),
                    ("lia", "Lia", &[("phone", Android)]),
                    ("sami", "Sami", &[("phone", Android), ("laptop", Laptop)]),
                    ("noa", "Noa", &[("phone", Iphone), ("desktop", Desktop)]),
                ],
                &["platform-six"],
            )),
            "new-laptop" => {
                let mut w = Self::preset("platform-six")?;
                w.preset = name.into();
                w.devices.push(DeviceSpec {
                    alias: "lia.laptop".into(),
                    person: w.who("lia")?,
                    platform: Laptop,
                    spare: true,
                });
                Some(w)
            }
            "notice-board" => {
                let mut w = Self::build(
                    name,
                    &[
                        ("mara", "Mara", &[("phone", Iphone), ("laptop", Laptop)]),
                        ("lia", "Lia", &[("phone", Android)]),
                        ("sami", "Sami", &[("phone", Android), ("laptop", Laptop)]),
                    ],
                    &["notice-board"],
                );
                for g in &mut w.groups {
                    g.admins_write = true;
                }
                Some(w)
            }
            _ => {
                let n: usize = name.strip_prefix("crowd-")?.parse().ok()?;
                (2..=MAX_CROWD).contains(&n).then(|| Self::crowd(name, n))
            }
        }
    }

    fn build(preset: &str, people: &[Cast<'_>], groups: &[&str]) -> Self {
        let mut w = Self {
            preset: preset.into(),
            people: Vec::new(),
            devices: Vec::new(),
            groups: Vec::new(),
        };
        for (alias, name, devices) in people {
            w.person(alias, name, devices);
        }
        let everyone: Vec<usize> = (0..w.people.len()).collect();
        for g in groups {
            w.groups.push(GroupSpec {
                alias: (*g).into(),
                members: everyone.clone(),
                admins_write: false,
            });
        }
        w
    }

    fn crowd(preset: &str, n: usize) -> Self {
        let mut w = Self::build(preset, &[], &[]);
        for i in 0..n {
            let alias = format!("traveller-{i}");
            let platform = if i.is_multiple_of(2) {
                Platform::Iphone
            } else {
                Platform::Android
            };
            w.person(&alias, &format!("Traveller {i}"), &[("phone", platform)]);
        }
        w.groups.push(GroupSpec {
            alias: "rush-hour".into(),
            members: (0..n).collect(),
            admins_write: false,
        });
        w
    }

    fn person(&mut self, alias: &str, name: &str, devices: &[(&str, Platform)]) {
        let person = self.people.len();
        let first = self.devices.len();
        for (d, platform) in devices {
            self.devices.push(DeviceSpec {
                alias: format!("{alias}.{d}"),
                person,
                platform: *platform,
                spare: false,
            });
        }
        self.people.push(Person {
            alias: alias.into(),
            name: name.into(),
            devices: (first..self.devices.len()).collect(),
        });
    }

    /// A device by alias.
    #[must_use]
    pub fn device(&self, alias: &str) -> Option<usize> {
        self.devices.iter().position(|d| d.alias == alias)
    }

    /// A person by alias.
    #[must_use]
    pub fn who(&self, alias: &str) -> Option<usize> {
        self.people.iter().position(|p| p.alias == alias)
    }

    /// A group by alias.
    #[must_use]
    pub fn group(&self, alias: &str) -> Option<usize> {
        self.groups.iter().position(|g| g.alias == alias)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_story_has_four_people_and_seven_devices() {
        let w = World::preset("platform-six").unwrap();
        assert_eq!((w.people.len(), w.devices.len()), (4, 7));
        let lia = &w.people[w.who("lia").unwrap()];
        assert_eq!(lia.devices.len(), 1, "taking Lia offline is unambiguous");
        assert!(World::preset("crowd-1024").is_some());
        for bad in ["", "crowd-1", "crowd-1025", "crowd-x", "nowhere"] {
            assert!(World::preset(bad).is_none(), "{bad}");
        }
    }
}
