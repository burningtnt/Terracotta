use serde::{Deserialize, Serialize};
use std::time::Instant;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "UPPERCASE")]
pub enum ProfileKind {
    Host,
    Guest,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TypedProfile<P = Profile> {
    #[serde(flatten)]
    pub profile: P,
    pub kind: ProfileKind,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Profile {
    machine_id: String,
    name: String,
    vendor: String,
}

pub struct ProfileSnapshot<'a> {
    pub machine_id: &'a str,
    pub name: &'a str,
    pub vendor: &'a str,
}

impl Profile {
    pub fn new(machine_id: String, name: String, vendor: String) -> Self {
        Self { machine_id, name, vendor }
    }

    pub fn update(&mut self, snapshot: &ProfileSnapshot) -> bool {
        fn update(target: &mut String, value: &str) -> bool {
            if target != value {
                *target = value.to_string();
                true
            } else {
                false
            }
        }

        let mut changed = false;
        changed |= update(&mut self.name, snapshot.name);
        changed |= update(&mut self.vendor, snapshot.vendor);
        changed
    }
    
    pub fn machine_id(&self) -> &str {
        &self.machine_id
    }
    
    pub fn name(&self) -> &str {
        &self.name
    }
    
    pub fn vendor(&self) -> &str {
        &self.vendor
    }
}

pub struct ServerProfileStorage {
    host: Profile,
    guests: Vec<TimedProfileRecord>,
    version: u32,
}

struct TimedProfileRecord {
    profile: Profile,
    timestamp: Instant,
}

impl ServerProfileStorage {
    pub fn new(machine_id: String, name: String, vendor: String) -> ServerProfileStorage {
        ServerProfileStorage {
            host: Profile { machine_id, name, vendor },
            guests: Vec::with_capacity(4),
            version: 0,
        }
    }

    pub fn update(&mut self, incoming: ProfileSnapshot) -> anyhow::Result<bool> {
        if incoming.machine_id == self.host.machine_id {
            anyhow::bail!("Incoming profile's machine_id conflicts with current host!")
        }

        let changed = match self.guests.iter().position(|profile| profile.profile.machine_id == incoming.machine_id) {
            Some(i) => {
                self.guests[i].timestamp = Instant::now();
                self.guests[i].profile.update(&incoming)
            }
            None => {
                self.guests.push(TimedProfileRecord {
                    profile: Profile {
                        machine_id: incoming.machine_id.to_string(),
                        name: incoming.name.to_string(),
                        vendor: incoming.vendor.to_string(),
                    },
                    timestamp: Instant::now(),
                });

                true
            }
        };

        if changed {
            self.version += 1;
        }
        Ok(changed)
    }

    pub(crate) fn expire_guests(&mut self) {
        let count = self.guests.len();
        self.guests.retain(|record| record.timestamp.elapsed().as_secs() < 10);
        if self.guests.len() != count {
            self.version += 1;
        }
    }

    pub fn local_profile(&self) -> &Profile {
        &self.host
    }

    pub fn remote_profiles(&self) -> impl Iterator<Item=TypedProfile<&Profile>> {
        self.guests.iter().map(|record| TypedProfile {
            profile: &record.profile,
            kind: ProfileKind::Guest,
        })
    }
    
    pub fn version(&self) -> u32 {
        self.version
    }
}

pub struct ClientProfileStorage {
    local: Profile,
    host: Profile,
    guests: Vec<Profile>,
    version: u32,
}

impl ClientProfileStorage {
    pub fn new(host: Profile, guests: Vec<Profile>, local: Profile) -> Self {
        Self { local, host, guests, version: 1 }
    }

    pub fn set(&mut self, guests: Vec<Profile>) {
        if self.guests != guests {
            self.guests = guests;
            self.version += 1;
        }
    }

    pub fn local_profile(&self) -> &Profile {
        &self.local
    }

    pub fn host_profile(&self) -> &Profile {
        &self.host
    }

    pub fn guest_profiles(&self) -> &[Profile] {
        &self.guests
    }

    pub fn version(&self) -> u32 {
        self.version
    }
}
