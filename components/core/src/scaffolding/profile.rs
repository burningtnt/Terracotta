use serde::{Deserialize, Serialize};
use std::iter;
use std::time::Instant;

#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum ProfileKind {
    Local,
    Host,
    Guest,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Profile {
    machine_id: String,
    name: String,
    vendor: String,
    kind: ProfileKind,
}

pub struct ProfileSnapshot<'a> {
    pub machine_id: &'a str,
    pub name: &'a str,
    pub vendor: &'a str,
}

impl Profile {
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
    
    pub fn kind(&self) -> ProfileKind {
        self.kind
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
            host: Profile {
                machine_id,
                name,
                vendor,
                kind: ProfileKind::Host,
            },
            guests: Vec::with_capacity(4),
            version: 0,
        }
    }

    pub fn update(&mut self, incoming: ProfileSnapshot) -> anyhow::Result<bool> {
        if incoming.machine_id == self.host.machine_id {
            anyhow::bail!("Incoming profile's machine_id conflicts with current host!")
        }

        let now = Instant::now();
        self.guests.retain(|profile| now.checked_duration_since(profile.timestamp).is_none_or(|d| d.as_secs() < 10));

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
                        kind: ProfileKind::Guest,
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

    pub fn profiles(&self) -> impl Iterator<Item=&'_ Profile> {
        iter::once(&self.host).chain(self.guests.iter().map(|r| &r.profile))
    }
    
    pub fn version(&self) -> u32 {
        self.version
    }
}

pub struct ClientProfileStorage {
    local: Profile,
    remotes: Vec<Profile>,
    version: u32,
}

impl ClientProfileStorage {
    pub fn new(machine_id: String, name: String, vendor: String) -> ClientProfileStorage {
        ClientProfileStorage {
            local: Profile {
                machine_id,
                name,
                vendor,
                kind: ProfileKind::Local,
            },
            remotes: Vec::with_capacity(4),
            version: 0,
        }
    }

    pub fn set(&mut self, profiles: &[Profile]) -> anyhow::Result<bool> {
        let mut mismatch = true;

        let local = profiles.iter().position(|p| p.machine_id == self.local.machine_id);
        if self.remotes.len() == profiles.len() - usize::from(local.is_some()) {
            'check_matched: {
                match local {
                    Some(local) => {
                        for i in 0..local {
                            if self.remotes[i] != profiles[i] {
                                break 'check_matched;
                            }
                        }
                        for i in (local + 1)..profiles.len() {
                            if self.remotes[i - 1] != profiles[i] {
                                break 'check_matched;
                            }
                        }
                    }
                    None => {
                        for i in 0..profiles.len() {
                            if self.remotes[i] != profiles[i] {
                                break 'check_matched;
                            }
                        }
                    }
                }

                mismatch = false;
            }
        }

        if mismatch {
            self.remotes.clear();
            match local {
                Some(local) => {
                    self.remotes.extend_from_slice(&profiles[0..local]);
                    self.remotes.extend_from_slice(&profiles[(local + 1)..]);
                }
                None => self.remotes.extend_from_slice(profiles)
            }

            self.version += 1;
        }
        Ok(mismatch)
    }

    pub fn profiles(&self) -> impl Iterator<Item=&'_ Profile> {
        iter::once(&self.local).chain(self.remotes.iter())
    }

    pub fn version(&self) -> u32 {
        self.version
    }
}