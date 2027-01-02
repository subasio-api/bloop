//! People, their devices, and how far each person is trusted.
//!
//! Local only: nothing here goes on the wire, so 0.4.2 peers are unaffected.
//! The older flat lists in `settings.json` (`saved`, `trusted`, `blocked`,
//! `labels`, `colors`, `phones`) stay the source of truth for which device
//! keys are saved and which save without asking. [`People::store`] writes them
//! back beside the richer `people` entry, so a downgraded app keeps working,
//! and [`People::load`] folds in anything an older app changed meanwhile.
//!
//! Trust is tied to a device's full public key, never to its name. A new key
//! that looks like a known device is held apart as a key change until the
//! person confirms it; it never inherits trust silently.
use anyhow::{Context, Result, ensure};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};

const GB: u64 = 1 << 30;
/// Held storage per person. [Default]
pub const HOLD_PER_PERSON: u64 = 2 * GB;
/// Held storage for everyone together. [Default]
pub const HOLD_TOTAL: u64 = 10 * GB;
/// Unreviewed held transfers expire after this. [Default]
pub const HOLD_EXPIRY_MS: u64 = 7 * 24 * 60 * 60 * 1000;
const HOUR_MS: u64 = 60 * 60 * 1000;
/// How far a stored last-seen time may lag behind a reachable device.
pub const SEEN_EVERY_MS: u64 = 10 * 60 * 1000;
const NAME: usize = 48;
const NOTES: usize = 1000;
const CAPS: usize = 16;
/// Devices under one person.
pub const DEVICES: usize = 32;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Tier {
    /// One-time sender. Always asked, never held, no messages or calls.
    #[default]
    Guest,
    /// My own devices.
    Own,
    /// A saved contact. Asked each time; thumbnails and notes allowed.
    Known,
    /// A friend who may leave files while I'm away.
    Trusted,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Kind {
    #[default]
    Computer,
    Phone,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Reach {
    #[default]
    Unknown,
    Online,
    Away,
    Offline,
}

/// Per-person switches. Only those the tier offers take effect; see [`Person::effective`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Permissions {
    pub auto_accept: bool,
    pub away_hold: bool,
    pub message: bool,
    pub interact: bool,
    pub clipboard: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Perm {
    AutoAccept,
    AwayHold,
    Message,
    Interact,
    Clipboard,
}

impl Permissions {
    /// What a tier starts with.
    pub fn defaults(tier: Tier) -> Self {
        match tier {
            Tier::Guest | Tier::Known => Self::default(),
            // Auto-hold with one-click save. Nobody is trusted more than
            // oneself, so messages and calls work here too.
            Tier::Own => Self {
                auto_accept: false,
                away_hold: true,
                message: true,
                interact: true,
                clipboard: true,
            },
            // Messages and calls on for trusted friends [Default]; holding is opt-in.
            Tier::Trusted => Self {
                message: true,
                interact: true,
                ..Self::default()
            },
        }
    }
    /// The switches a tier can turn on at all.
    pub fn offered(tier: Tier) -> Self {
        match tier {
            Tier::Guest | Tier::Known => Self::default(),
            Tier::Own => Self {
                auto_accept: true,
                away_hold: true,
                message: true,
                interact: true,
                clipboard: true,
            },
            Tier::Trusted => Self {
                auto_accept: true,
                away_hold: true,
                message: true,
                interact: true,
                clipboard: false,
            },
        }
    }
    pub fn get(&self, p: Perm) -> bool {
        match p {
            Perm::AutoAccept => self.auto_accept,
            Perm::AwayHold => self.away_hold,
            Perm::Message => self.message,
            Perm::Interact => self.interact,
            Perm::Clipboard => self.clipboard,
        }
    }
    fn set(&mut self, p: Perm, on: bool) {
        match p {
            Perm::AutoAccept => self.auto_accept = on,
            Perm::AwayHold => self.away_hold = on,
            Perm::Message => self.message = on,
            Perm::Interact => self.interact = on,
            Perm::Clipboard => self.clipboard = on,
        }
    }
    fn and(self, o: Self) -> Self {
        Self {
            auto_accept: self.auto_accept && o.auto_accept,
            away_hold: self.away_hold && o.away_hold,
            message: self.message && o.message,
            interact: self.interact && o.interact,
            clipboard: self.clipboard && o.clipboard,
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Device {
    /// The device's full public key.
    pub key: String,
    /// The name the device gave itself.
    pub name: String,
    pub kind: Kind,
    /// What it speaks, for example `0.4.2`, `0.5.0`, `pwa`, `msg`, `interact`.
    pub caps: BTreeSet<String>,
    pub reach: Reach,
    /// Milliseconds since 1970.
    pub last_seen: u64,
    /// Set while this key claims to replace that device and nobody has confirmed it.
    pub replaces: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Person {
    pub id: String,
    pub name: String,
    /// Badge colour; empty means the default.
    pub color: String,
    pub notes: String,
    /// A verified identity key above the device keys, once one exists.
    pub root: Option<String>,
    /// A different identity key that was presented and not yet confirmed.
    pub root_claim: Option<String>,
    pub tier: Tier,
    pub perms: Permissions,
    pub muted: bool,
    pub hold_paused: bool,
    pub hold_quota: u64,
    pub hold_expiry_ms: u64,
    pub devices: Vec<Device>,
    /// Tell them while I am writing to them. Off is not written, so without
    /// Bloop Message the settings are the ones 0.6.0 writes.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub typing: bool,
    /// Tell them when I have read their messages. Off is not written either.
    #[serde(skip_serializing_if = "std::ops::Not::not")]
    pub receipts: bool,
}

impl Default for Person {
    fn default() -> Self {
        Self {
            id: String::new(),
            name: String::new(),
            color: String::new(),
            notes: String::new(),
            root: None,
            root_claim: None,
            tier: Tier::Guest,
            perms: Permissions::default(),
            muted: false,
            hold_paused: false,
            hold_quota: HOLD_PER_PERSON,
            hold_expiry_ms: HOLD_EXPIRY_MS,
            devices: Vec::new(),
            typing: false,
            receipts: false,
        }
    }
}

impl Person {
    /// The switches that actually apply: the tier bounds them, and an
    /// unconfirmed identity change suspends them all.
    pub fn effective(&self) -> Permissions {
        if self.root_claim.is_some() {
            return Permissions::default();
        }
        self.perms.and(Permissions::offered(self.tier))
    }
    pub fn last_seen(&self) -> u64 {
        self.devices.iter().map(|d| d.last_seen).max().unwrap_or(0)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Change {
    /// A new device key claims to be one of this person's devices.
    Device,
    /// The person's identity key changed.
    Root,
}

/// A warning to show until the person confirms or rejects it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct KeyChange {
    pub what: Change,
    pub person: String,
    pub name: String,
    pub old: String,
    pub new: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Arrival {
    /// Straight to the save folder.
    Save,
    /// Show the request.
    Ask,
    /// Into the holding area.
    Hold,
    /// Refuse without asking.
    Decline,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum What {
    Thumbnails,
    Notes,
    Message,
    Call,
    Clipboard,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    NotAllowed,
    PersonFull,
    AllFull,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Paired {
    /// A device already saved here; only its name was refreshed.
    Updated,
    /// Saved as a new person.
    New,
    /// Looks like a known device with a new key. Held apart until confirmed.
    KeyChanged,
}

/// One change from the Friends & Devices window, as typed IPC.
#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(tag = "do", rename_all = "kebab-case")]
pub enum Action {
    Tier {
        person: String,
        tier: Tier,
    },
    Permission {
        person: String,
        perm: Perm,
        on: bool,
    },
    Rename {
        person: String,
        name: String,
    },
    Notes {
        person: String,
        notes: String,
    },
    Color {
        person: String,
        color: String,
    },
    Mute {
        person: String,
        on: bool,
    },
    PauseHold {
        person: String,
        on: bool,
    },
    Typing {
        person: String,
        on: bool,
    },
    Receipts {
        person: String,
        on: bool,
    },
    HoldLimits {
        person: String,
        quota: u64,
        expiry_ms: u64,
    },
    HoldTotal {
        total: u64,
    },
    Link {
        key: String,
        person: String,
    },
    Split {
        key: String,
    },
    Revoke {
        key: String,
    },
    Remove {
        person: String,
    },
    ConfirmKey {
        key: String,
    },
    RejectKey {
        key: String,
    },
    ConfirmRoot {
        person: String,
    },
    RejectRoot {
        person: String,
    },
}

/// A person as the window shows them: what is switched on, what actually
/// applies and what the tier offers, so the UI never decides trust itself.
#[derive(Serialize)]
pub struct PersonView<'a> {
    #[serde(flatten)]
    pub person: &'a Person,
    pub effective: Permissions,
    pub offered: Permissions,
    pub last_seen: u64,
    /// Notices for devices known to run a release below the supported
    /// minimum. Shown only; saved files and history are untouched.
    pub outdated: Vec<String>,
    /// The keys of those same devices, so the relay allowlist Settings
    /// prepares can leave them out (the relay itself sees no release).
    pub outdated_keys: Vec<String>,
}

#[derive(Serialize)]
pub struct View<'a> {
    pub people: Vec<PersonView<'a>>,
    pub alerts: Vec<KeyChange>,
    pub hold_total: u64,
}

/// The flat 0.4.2 lists.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Legacy {
    pub trusted: Vec<String>,
    pub saved: BTreeMap<String, String>,
    pub labels: BTreeMap<String, String>,
    pub colors: BTreeMap<String, String>,
    pub phones: Vec<String>,
    pub blocked: BTreeMap<String, String>,
}

impl Legacy {
    pub fn read(settings: &Value) -> Self {
        serde_json::from_value(settings.clone()).unwrap_or_default()
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct People {
    pub people: Vec<Person>,
    /// Blocked or revoked keys and the names they used.
    pub blocked: BTreeMap<String, String>,
    pub hold_total: u64,
}

impl Default for People {
    fn default() -> Self {
        Self {
            people: Vec::new(),
            blocked: BTreeMap::new(),
            hold_total: HOLD_TOTAL,
        }
    }
}

fn tidy(s: &str, max: usize) -> String {
    let s: String = s.chars().filter(|c| !c.is_control()).collect();
    s.trim().chars().take(max).collect()
}

fn short(key: &str) -> String {
    key.chars().take(6).collect::<String>().to_uppercase()
}

impl People {
    /// Read `settings.json`: the `people` entry if there is a sound one, then
    /// the flat lists on top. Existing 0.4.2 devices become one-device people.
    pub fn load(settings: &Value) -> Self {
        let mut people: People = settings
            .get("people")
            .cloned()
            .and_then(|v| serde_json::from_value(v).ok())
            .unwrap_or_default();
        people.repair();
        people.reconcile(&Legacy::read(settings));
        people
    }

    /// Write both forms into `settings.json`, leaving every other entry alone.
    pub fn store(&self, settings: &mut Value) -> Result<()> {
        let obj = settings
            .as_object_mut()
            .context("Settings are not an object")?;
        if let Value::Object(map) = serde_json::to_value(self.legacy())? {
            for (k, v) in map {
                obj.insert(k, v);
            }
        }
        obj.insert("people".into(), serde_json::to_value(self)?);
        Ok(())
    }

    /// The flat lists, as the engine and older builds understand them.
    pub fn legacy(&self) -> Legacy {
        let mut l = Legacy {
            blocked: self.blocked.clone(),
            ..Legacy::default()
        };
        for p in &self.people {
            let save = p.effective().auto_accept;
            for d in &p.devices {
                l.saved.insert(d.key.clone(), d.name.clone());
                if save && d.replaces.is_none() {
                    l.trusted.push(d.key.clone());
                }
                if !p.name.is_empty() && p.name != d.name {
                    l.labels.insert(d.key.clone(), p.name.clone());
                }
                if !p.color.is_empty() {
                    l.colors.insert(d.key.clone(), p.color.clone());
                }
                if d.kind == Kind::Phone {
                    l.phones.push(d.key.clone());
                }
            }
        }
        l
    }

    /// Make a hand-edited or damaged `people` entry safe to use.
    fn repair(&mut self) {
        let mut seen = BTreeSet::new();
        for p in &mut self.people {
            p.devices
                .retain(|d| !d.key.is_empty() && seen.insert(d.key.clone()));
            p.devices.truncate(DEVICES);
            p.name = tidy(&p.name, NAME);
            p.notes = tidy(&p.notes, NOTES);
            for d in &mut p.devices {
                d.name = tidy(&d.name, NAME);
                if d.replaces.as_deref() == Some(d.key.as_str()) {
                    d.replaces = None;
                }
            }
        }
        self.people.retain(|p| !p.devices.is_empty());
        self.hold_total = self.hold_total.min(HOLD_TOTAL * 100);
        let mut ids = BTreeSet::new();
        for i in 0..self.people.len() {
            if self.people[i].id.is_empty() || ids.contains(&self.people[i].id) {
                let base = self.people[i].devices[0].key.clone();
                let mut id = base.clone();
                let mut n = 2;
                while ids.contains(&id) || self.people.iter().any(|p| p.id == id) {
                    id = format!("{base}-{n}");
                    n += 1;
                }
                self.people[i].id = id;
            }
            ids.insert(self.people[i].id.clone());
            let total = self.hold_total;
            let p = &mut self.people[i];
            p.hold_quota = p.hold_quota.min(total);
            p.hold_expiry_ms = p.hold_expiry_ms.clamp(HOUR_MS, 365 * 24 * HOUR_MS);
        }
    }

    /// Apply the flat lists: they decide which keys are saved, blocked and
    /// saved without asking.
    fn reconcile(&mut self, l: &Legacy) {
        self.blocked = l.blocked.clone();
        let mut wanted: BTreeSet<&str> = l.saved.keys().map(String::as_str).collect();
        wanted.extend(l.trusted.iter().map(String::as_str));
        for k in l.blocked.keys() {
            wanted.remove(k.as_str());
        }
        for p in &mut self.people {
            p.devices.retain(|d| wanted.contains(d.key.as_str()));
        }
        self.people.retain(|p| !p.devices.is_empty());
        for key in &wanted {
            if self.find(key).is_none() {
                let name = l
                    .saved
                    .get(*key)
                    .map(|n| tidy(n, NAME))
                    .filter(|n| !n.is_empty())
                    .unwrap_or_else(|| format!("Computer {}", short(key)));
                let phone = l.phones.iter().any(|p| p == key);
                let cap = if phone { "pwa" } else { "0.4.2" };
                let device = Device {
                    key: key.to_string(),
                    name,
                    kind: if phone { Kind::Phone } else { Kind::Computer },
                    caps: BTreeSet::from([cap.to_owned()]),
                    ..Device::default()
                };
                let tier = if l.trusted.iter().any(|t| t == key) {
                    Tier::Own
                } else {
                    Tier::Known
                };
                self.add_person(device, tier);
            }
        }
        for p in &mut self.people {
            for d in &mut p.devices {
                if let Some(n) = l.saved.get(&d.key).map(|n| tidy(n, NAME))
                    && !n.is_empty()
                {
                    d.name = n;
                }
                d.kind = if l.phones.contains(&d.key) {
                    Kind::Phone
                } else {
                    Kind::Computer
                };
            }
            if let [d] = p.devices.as_slice() {
                p.name = l
                    .labels
                    .get(&d.key)
                    .map(|n| tidy(n, NAME))
                    .filter(|n| !n.is_empty())
                    .unwrap_or_else(|| d.name.clone());
                p.color = l
                    .colors
                    .get(&d.key)
                    .map(|c| tidy(c, 16))
                    .unwrap_or_default();
            }
            // Save without asking only if every confirmed device is on the list:
            // a group never gains trust that one of its devices lacked.
            let mut confirmed = p.devices.iter().filter(|d| d.replaces.is_none()).peekable();
            let all = confirmed.peek().is_some() && confirmed.all(|d| l.trusted.contains(&d.key));
            let saves = p.effective().auto_accept;
            if all && !saves {
                if !matches!(p.tier, Tier::Own | Tier::Trusted) || p.root_claim.is_some() {
                    p.tier = Tier::Own;
                    p.perms = Permissions::defaults(Tier::Own);
                    p.root_claim = None;
                }
                p.perms.auto_accept = true;
            } else if !all && saves {
                p.perms.auto_accept = false;
            }
        }
    }

    fn add_person(&mut self, device: Device, tier: Tier) -> String {
        let base = device.key.clone();
        let mut id = base.clone();
        let mut n = 2;
        while self.people.iter().any(|p| p.id == id) {
            id = format!("{base}-{n}");
            n += 1;
        }
        self.people.push(Person {
            id: id.clone(),
            name: device.name.clone(),
            tier,
            perms: Permissions::defaults(tier),
            devices: vec![device],
            ..Person::default()
        });
        id
    }

    fn find(&self, key: &str) -> Option<(usize, usize)> {
        self.people
            .iter()
            .enumerate()
            .find_map(|(i, p)| p.devices.iter().position(|d| d.key == key).map(|j| (i, j)))
    }

    fn person_mut(&mut self, id: &str) -> Result<&mut Person> {
        self.people
            .iter_mut()
            .find(|p| p.id == id)
            .context("That person is no longer saved")
    }

    pub fn person(&self, id: &str) -> Option<&Person> {
        self.people.iter().find(|p| p.id == id)
    }

    pub fn device(&self, key: &str) -> Option<(&Person, &Device)> {
        self.find(key)
            .map(|(i, j)| (&self.people[i], &self.people[i].devices[j]))
    }

    /// The person behind a key, if that key is saved, not blocked and has no
    /// unconfirmed key change.
    fn vouched(&self, key: &str) -> Option<&Person> {
        if self.blocked.contains_key(key) {
            return None;
        }
        let (p, d) = self.device(key)?;
        (d.replaces.is_none() && p.root_claim.is_none()).then_some(p)
    }

    /// Is this one of your own devices, with nothing about it in doubt?
    pub fn own(&self, key: &str) -> bool {
        self.vouched(key).is_some_and(|p| p.tier == Tier::Own)
    }

    /// Whether somebody met in a group may be there with you. Being there says
    /// nothing else about them.
    pub fn fellow(&self, key: &str) -> bool {
        !self.blocked.contains_key(key)
            && (self.device(key).is_none() || self.vouched(key).is_some())
    }
    /// Your own computers and phones, with nothing about them in doubt.
    pub fn own_devices(&self) -> Vec<String> {
        (self.people.iter().flat_map(|p| &p.devices))
            .filter(|d| self.own(&d.key))
            .map(|d| d.key.clone())
            .collect()
    }

    /// Your own computers, with nothing about them in doubt.
    pub fn own_computers(&self) -> Vec<String> {
        (self.people.iter().flat_map(|p| &p.devices))
            .filter(|d| d.kind == Kind::Computer && self.own(&d.key))
            .map(|d| d.key.clone())
            .collect()
    }

    /// What to do with a transfer from this key. `away` means nobody answered
    /// in time or the computer is locked.
    pub fn incoming(&self, key: &str, away: bool) -> Arrival {
        if self.blocked.contains_key(key) {
            return Arrival::Decline;
        }
        let Some(p) = self.vouched(key) else {
            return Arrival::Ask;
        };
        let e = p.effective();
        if e.auto_accept {
            Arrival::Save
        } else if e.away_hold && !p.hold_paused && (away || p.tier == Tier::Own) {
            Arrival::Hold
        } else {
            Arrival::Ask
        }
    }

    pub fn may(&self, key: &str, what: What) -> bool {
        let Some(p) = self.vouched(key) else {
            return false;
        };
        let e = p.effective();
        match what {
            What::Thumbnails | What::Notes => p.tier != Tier::Guest,
            What::Message => e.message,
            What::Call => e.interact,
            What::Clipboard => e.clipboard,
        }
    }

    /// Notices from this key stay silent.
    pub fn quiet(&self, key: &str) -> bool {
        self.device(key).is_some_and(|(p, _)| p.muted)
    }

    /// Whether `size` more bytes may be held for this key, given what is held
    /// already for the same person and for everyone.
    pub fn may_hold(
        &self,
        key: &str,
        size: u64,
        held_by_person: u64,
        held_total: u64,
    ) -> Result<(), Refusal> {
        let p = self.vouched(key).ok_or(Refusal::NotAllowed)?;
        if !p.effective().away_hold || p.hold_paused {
            return Err(Refusal::NotAllowed);
        }
        if held_by_person.saturating_add(size) > p.hold_quota {
            return Err(Refusal::PersonFull);
        }
        if held_total.saturating_add(size) > self.hold_total {
            return Err(Refusal::AllFull);
        }
        Ok(())
    }

    /// A held transfer that has waited longer than its person allows.
    pub fn expired(&self, key: &str, held_at: u64, now: u64) -> bool {
        let limit = self
            .device(key)
            .map_or(HOLD_EXPIRY_MS, |(p, _)| p.hold_expiry_ms);
        now.saturating_sub(held_at) >= limit
    }

    /// Warnings to show until they are confirmed or rejected.
    pub fn alerts(&self) -> Vec<KeyChange> {
        let mut out = Vec::new();
        for p in &self.people {
            if let (Some(old), Some(new)) = (&p.root, &p.root_claim) {
                out.push(KeyChange {
                    what: Change::Root,
                    person: p.id.clone(),
                    name: p.name.clone(),
                    old: old.clone(),
                    new: new.clone(),
                });
            }
            for d in &p.devices {
                if let Some(old) = &d.replaces {
                    out.push(KeyChange {
                        what: Change::Device,
                        person: p.id.clone(),
                        name: p.name.clone(),
                        old: old.clone(),
                        new: d.key.clone(),
                    });
                }
            }
        }
        out
    }

    /// Save a device that just proved who it is with a pairing code.
    pub fn pair(&mut self, key: &str, name: &str, kind: Kind) -> Paired {
        let name = match tidy(name, NAME) {
            n if n.is_empty() => format!("Computer {}", short(key)),
            n => n,
        };
        self.blocked.remove(key);
        if let Some((i, j)) = self.find(key) {
            self.people[i].devices[j].name = name;
            return Paired::Updated;
        }
        let device = Device {
            key: key.to_owned(),
            name: name.clone(),
            kind,
            ..Device::default()
        };
        let lower = name.to_lowercase();
        let twin = self.people.iter().enumerate().find_map(|(i, p)| {
            if p.tier == Tier::Guest || p.devices.len() >= DEVICES {
                return None;
            }
            p.devices
                .iter()
                .find(|d| d.replaces.is_none() && d.kind == kind && d.name.to_lowercase() == lower)
                .map(|d| (i, d.key.clone()))
        });
        if let Some((i, old)) = twin {
            self.people[i].devices.push(Device {
                replaces: Some(old),
                ..device
            });
            return Paired::KeyChanged;
        }
        self.add_person(device, Tier::Known);
        Paired::New
    }

    /// Yes, the new key is that device now. The old key is forgotten.
    pub fn confirm_key_change(&mut self, new: &str) -> Result<()> {
        let (i, j) = self.find(new).context("That device is no longer saved")?;
        let old = self.people[i].devices[j]
            .replaces
            .take()
            .context("Nothing to confirm")?;
        self.people[i].devices.retain(|d| d.key != old);
        Ok(())
    }

    /// No, it is someone else. The new key becomes its own saved contact.
    pub fn reject_key_change(&mut self, new: &str) -> Result<String> {
        let (i, j) = self.find(new).context("That device is no longer saved")?;
        ensure!(
            self.people[i].devices[j].replaces.is_some(),
            "Nothing to reject"
        );
        let mut device = self.people[i].devices.remove(j);
        device.replaces = None;
        Ok(self.add_person(device, Tier::Known))
    }

    /// Record the identity key a person presented. A different one than before
    /// raises a warning and suspends their permissions; it never replaces the old one.
    pub fn present_root(&mut self, id: &str, root: &str) -> Result<bool> {
        let root = tidy(root, 128);
        ensure!(!root.is_empty(), "Missing identity key");
        let p = self.person_mut(id)?;
        match &p.root {
            None => {
                p.root = Some(root);
                Ok(false)
            }
            Some(r) if *r == root => Ok(false),
            Some(_) => {
                p.root_claim = Some(root);
                Ok(true)
            }
        }
    }

    pub fn confirm_root(&mut self, id: &str) -> Result<()> {
        let p = self.person_mut(id)?;
        let claim = p.root_claim.take().context("Nothing to confirm")?;
        p.root = Some(claim);
        Ok(())
    }

    pub fn reject_root(&mut self, id: &str) -> Result<()> {
        let p = self.person_mut(id)?;
        p.root_claim.take().context("Nothing to reject")?;
        Ok(())
    }

    /// Changing the tier resets the switches to that tier's defaults.
    pub fn set_tier(&mut self, id: &str, tier: Tier) -> Result<()> {
        let p = self.person_mut(id)?;
        p.tier = tier;
        p.perms = Permissions::defaults(tier);
        (p.typing, p.receipts) = (false, false);
        Ok(())
    }

    pub fn set_permission(&mut self, id: &str, perm: Perm, on: bool) -> Result<()> {
        let p = self.person_mut(id)?;
        ensure!(
            !on || Permissions::offered(p.tier).get(perm),
            "Not available for this kind of contact"
        );
        p.perms.set(perm, on);
        Ok(())
    }

    pub fn rename(&mut self, id: &str, name: &str) -> Result<()> {
        let name = tidy(name, NAME);
        ensure!(!name.is_empty(), "Enter a name");
        self.person_mut(id)?.name = name;
        Ok(())
    }

    pub fn set_color(&mut self, id: &str, color: &str) -> Result<()> {
        let color = tidy(color, 16);
        self.person_mut(id)?.color = if color == "blue" {
            String::new()
        } else {
            color
        };
        Ok(())
    }

    pub fn set_notes(&mut self, id: &str, notes: &str) -> Result<()> {
        self.person_mut(id)?.notes = tidy(notes, NOTES);
        Ok(())
    }

    pub fn set_muted(&mut self, id: &str, muted: bool) -> Result<()> {
        self.person_mut(id)?.muted = muted;
        Ok(())
    }

    pub fn set_hold_paused(&mut self, id: &str, paused: bool) -> Result<()> {
        self.person_mut(id)?.hold_paused = paused;
        Ok(())
    }

    /// Change what a person is told about me. Only for someone who may write
    /// here: it means nothing for anyone else.
    fn set_tells(&mut self, id: &str, change: impl Fn(&mut Person)) -> Result<()> {
        let p = self.person_mut(id)?;
        ensure!(
            Permissions::offered(p.tier).message,
            "Not available for this kind of contact"
        );
        change(p);
        Ok(())
    }

    pub fn set_hold_limits(&mut self, id: &str, quota: u64, expiry_ms: u64) -> Result<()> {
        let total = self.hold_total;
        ensure!(quota <= total, "More than the space allowed for everyone");
        ensure!(
            (HOUR_MS..=365 * 24 * HOUR_MS).contains(&expiry_ms),
            "Choose between an hour and a year"
        );
        let p = self.person_mut(id)?;
        p.hold_quota = quota;
        p.hold_expiry_ms = expiry_ms;
        Ok(())
    }

    /// Set how much may be held for everyone together, from 1 GB to the most
    /// a repaired settings file allows. Anyone whose own limit is now above it
    /// comes down to it. Files already held stay; nothing new fits until
    /// there is room again.
    pub fn set_hold_total(&mut self, total: u64) -> Result<()> {
        ensure!(
            (GB..=HOLD_TOTAL * 100).contains(&total),
            "Choose between 1 GB and 1000 GB"
        );
        self.hold_total = total;
        for p in &mut self.people {
            p.hold_quota = p.hold_quota.min(total);
        }
        Ok(())
    }

    /// Note how and when a device was last reached.
    pub fn seen(&mut self, key: &str, reach: Reach, now: u64) {
        if let Some((i, j)) = self.find(key) {
            let d = &mut self.people[i].devices[j];
            d.reach = reach;
            d.last_seen = d.last_seen.max(now);
        }
    }

    /// Record what a reachability check found, and say whether the stored
    /// entry changed enough to be worth writing. A reachable device moves its
    /// last-seen time forward at most once per [`SEEN_EVERY_MS`], so frequent
    /// checks never turn into frequent disk writes. Not reachable keeps the
    /// last time it was. Reachability grants nothing: trust is unaffected.
    pub fn observe(&mut self, key: &str, reach: Reach, now: u64) -> bool {
        let Some((i, j)) = self.find(key) else {
            return false;
        };
        let d = &mut self.people[i].devices[j];
        let changed = d.reach != reach
            || (reach == Reach::Online && now.saturating_sub(d.last_seen) >= SEEN_EVERY_MS);
        if changed {
            d.reach = reach;
            if reach == Reach::Online {
                d.last_seen = d.last_seen.max(now);
            }
        }
        changed
    }

    pub fn set_caps<'a>(&mut self, key: &str, caps: impl IntoIterator<Item = &'a str>) {
        let caps: BTreeSet<String> = caps
            .into_iter()
            .map(|c| tidy(c, 16).to_lowercase())
            .filter(|c| {
                !c.is_empty()
                    && c.chars()
                        .all(|ch| ch.is_ascii_alphanumeric() || ch == '.' || ch == '-')
            })
            .take(CAPS)
            .collect();
        if let Some((i, j)) = self.find(key) {
            self.people[i].devices[j].caps = caps;
        }
    }

    /// Save the release a device said about itself, in place of any release
    /// label saved before; other labels (`pwa`, `msg`, ...) stay. Something
    /// that is not a release number changes nothing. True when it changed.
    pub fn hear_release(&mut self, key: &str, release: &str) -> bool {
        let Some(release) = crate::update::Release::parse(release) else {
            return false;
        };
        let Some((i, j)) = self.find(key) else {
            return false;
        };
        let d = &mut self.people[i].devices[j];
        let mut caps: BTreeSet<String> = (d.caps.iter())
            .filter(|c| crate::update::Release::parse(c).is_none())
            .take(CAPS - 1)
            .cloned()
            .collect();
        caps.insert(release.to_string());
        if caps == d.caps {
            return false;
        }
        d.caps = caps;
        true
    }

    /// Put a device under another person. It takes that person's trust.
    pub fn link(&mut self, key: &str, into: &str) -> Result<()> {
        let (i, j) = self.find(key).context("That device is no longer saved")?;
        ensure!(
            self.people[i].devices[j].replaces.is_none(),
            "Confirm or reject the new key first"
        );
        let target = self
            .people
            .iter()
            .position(|p| p.id == into)
            .context("That person is no longer saved")?;
        if target == i {
            return Ok(());
        }
        ensure!(
            self.people[target].devices.len() < DEVICES,
            "Too many devices for one person"
        );
        let device = self.people[i].devices.remove(j);
        self.people[target].devices.push(device);
        if self.people[i].devices.is_empty() {
            self.people.remove(i);
        }
        Ok(())
    }

    /// Give a device its own entry again, at the same tier with default switches.
    pub fn split(&mut self, key: &str) -> Result<String> {
        let (i, j) = self.find(key).context("That device is no longer saved")?;
        ensure!(
            self.people[i].devices[j].replaces.is_none(),
            "Confirm or reject the new key first"
        );
        if self.people[i].devices.len() == 1 {
            return Ok(self.people[i].id.clone());
        }
        let tier = self.people[i].tier;
        let device = self.people[i].devices.remove(j);
        Ok(self.add_person(device, tier))
    }

    /// Stop trusting one device key. It is declined from now on.
    pub fn revoke(&mut self, key: &str) -> Result<()> {
        let (i, j) = self.find(key).context("That device is no longer saved")?;
        let device = self.people[i].devices.remove(j);
        if self.people[i].devices.is_empty() {
            self.people.remove(i);
        }
        self.blocked.insert(device.key, device.name);
        Ok(())
    }

    /// Forget a person and all their devices. They become strangers, not blocked.
    pub fn remove_person(&mut self, id: &str) -> Result<()> {
        let i = self
            .people
            .iter()
            .position(|p| p.id == id)
            .context("That person is no longer saved")?;
        self.people.remove(i);
        Ok(())
    }

    /// Carry out one change from the window. Every rule above still applies.
    pub fn apply(&mut self, action: Action) -> Result<()> {
        match action {
            Action::Tier { person, tier } => self.set_tier(&person, tier),
            Action::Permission { person, perm, on } => self.set_permission(&person, perm, on),
            Action::Rename { person, name } => self.rename(&person, &name),
            Action::Notes { person, notes } => self.set_notes(&person, &notes),
            Action::Color { person, color } => self.set_color(&person, &color),
            Action::Mute { person, on } => self.set_muted(&person, on),
            Action::PauseHold { person, on } => self.set_hold_paused(&person, on),
            Action::Typing { person, on } => self.set_tells(&person, |p| p.typing = on),
            Action::Receipts { person, on } => self.set_tells(&person, |p| p.receipts = on),
            Action::HoldLimits {
                person,
                quota,
                expiry_ms,
            } => self.set_hold_limits(&person, quota, expiry_ms),
            Action::HoldTotal { total } => self.set_hold_total(total),
            Action::Link { key, person } => self.link(&key, &person),
            Action::Split { key } => self.split(&key).map(drop),
            Action::Revoke { key } => self.revoke(&key),
            Action::Remove { person } => self.remove_person(&person),
            Action::ConfirmKey { key } => self.confirm_key_change(&key),
            Action::RejectKey { key } => self.reject_key_change(&key).map(drop),
            Action::ConfirmRoot { person } => self.confirm_root(&person),
            Action::RejectRoot { person } => self.reject_root(&person),
        }
    }

    pub fn view(&self) -> View<'_> {
        View {
            people: self
                .people
                .iter()
                .map(|p| PersonView {
                    person: p,
                    effective: p.effective(),
                    offered: Permissions::offered(p.tier),
                    last_seen: p.last_seen(),
                    outdated: p
                        .devices
                        .iter()
                        .filter_map(|d| {
                            crate::update::peer_notice(
                                d.caps.iter().map(String::as_str),
                                crate::update::MIN_PEER,
                            )
                            .map(|n| format!("{}: {n}", d.name))
                        })
                        .collect(),
                    outdated_keys: p
                        .devices
                        .iter()
                        .filter(|d| {
                            !crate::update::peer_supported(
                                d.caps.iter().map(String::as_str),
                                crate::update::MIN_PEER,
                            )
                        })
                        .map(|d| d.key.clone())
                        .collect(),
                })
                .collect(),
            alerts: self.alerts(),
            hold_total: self.hold_total,
        }
    }

    /// The saved devices that share a person with `key`, `key` included, so
    /// the older per-device "Accept automatically" switch moves the whole
    /// person at once. Unconfirmed keys are never part of it.
    pub fn siblings(&self, key: &str) -> Result<Vec<String>> {
        let Some((p, d)) = self.device(key) else {
            return Ok(vec![key.to_owned()]);
        };
        ensure!(d.replaces.is_none(), "Confirm or reject the new key first");
        Ok(p.devices
            .iter()
            .filter(|d| d.replaces.is_none())
            .map(|d| d.key.clone())
            .collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn k(c: char) -> String {
        c.to_string().repeat(64)
    }

    /// Settings as 0.4.2 writes them, with entries this module does not own.
    fn v042() -> Value {
        let (a, b, c, d) = (k('a'), k('b'), k('c'), k('d'));
        serde_json::from_str(&format!(
            r#"{{"schema":1,"offline":false,"light":true,"folder":null,
            "trusted":["{a}"],
            "saved":{{"{a}":"Alex's MacBook","{b}":"Studio","{c}":"Maya's iPhone"}},
            "labels":{{"{b}":"Sam"}},"colors":{{"{b}":"green"}},"phones":["{c}"],
            "blocked":{{"{d}":"Spam"}},"pinned":["{b}"],"routes":{{"{a}":"route-a"}},
            "rooms":["film"]}}"#
        ))
        .unwrap()
    }

    fn sorted(mut v: Vec<String>) -> Vec<String> {
        v.sort();
        v
    }

    #[test]
    fn v042_settings_migrate_without_loss() {
        let s = v042();
        let p = People::load(&s);
        assert_eq!(p.people.len(), 3);
        let (mac, dev) = p.device(&k('a')).unwrap();
        assert_eq!((mac.tier, mac.name.as_str()), (Tier::Own, "Alex's MacBook"));
        assert!(
            mac.effective().auto_accept,
            "own devices still save without asking"
        );
        assert_eq!(dev.caps, BTreeSet::from(["0.4.2".to_owned()]));
        let (sam, _) = p.device(&k('b')).unwrap();
        assert_eq!(
            (sam.tier, sam.name.as_str(), sam.color.as_str()),
            (Tier::Known, "Sam", "green")
        );
        assert_eq!(sam.effective(), Permissions::default());
        let (_, phone) = p.device(&k('c')).unwrap();
        assert_eq!(phone.kind, Kind::Phone);
        assert!(p.device(&k('d')).is_none());
        assert_eq!(p.incoming(&k('d'), false), Arrival::Decline);

        // The flat lists come back exactly as they were.
        let old = Legacy::read(&s);
        let new = p.legacy();
        assert_eq!(sorted(new.trusted.clone()), sorted(old.trusted.clone()));
        assert_eq!(new.saved, old.saved);
        assert_eq!(new.labels, old.labels);
        assert_eq!(new.colors, old.colors);
        assert_eq!(sorted(new.phones.clone()), sorted(old.phones.clone()));
        assert_eq!(new.blocked, old.blocked);
    }

    #[test]
    fn storing_keeps_other_settings_and_reloads_identically() {
        let mut s = v042();
        let mut p = People::load(&s);
        let sam = p.device(&k('b')).unwrap().0.id.clone();
        p.set_notes(&sam, "Film club").unwrap();
        p.set_tier(&sam, Tier::Trusted).unwrap();
        p.set_permission(&sam, Perm::AwayHold, true).unwrap();
        p.store(&mut s).unwrap();
        for key in ["pinned", "routes", "rooms", "light", "schema"] {
            assert_eq!(s[key], v042()[key], "{key} untouched");
        }
        assert_eq!(People::load(&s), p);
        // An older build reads the same file as before.
        assert_eq!(Legacy::read(&s).saved, Legacy::read(&v042()).saved);
    }

    #[test]
    fn missing_or_damaged_people_entry_rebuilds_from_the_lists() {
        let mut s = v042();
        s["people"] = serde_json::json!("not a list");
        assert_eq!(People::load(&s).people.len(), 3);
        let empty = People::load(&serde_json::json!({}));
        assert!(empty.people.is_empty());
        let only_trusted = People::load(&serde_json::json!({"trusted": [k('e')]}));
        let (p, d) = only_trusted.device(&k('e')).unwrap();
        assert_eq!((p.tier, d.name.as_str()), (Tier::Own, "Computer EEEEEE"));
    }

    #[test]
    fn duplicate_keys_in_a_damaged_entry_cannot_split_trust() {
        let mut s = v042();
        let mut p = People::load(&s);
        let mut copy = p.people[0].clone();
        copy.tier = Tier::Trusted;
        copy.perms.auto_accept = true;
        copy.id = p.people[1].id.clone();
        p.people.push(copy);
        s["people"] = serde_json::to_value(&p).unwrap();
        let loaded = People::load(&s);
        assert_eq!(loaded.people.len(), 3);
        let ids: BTreeSet<_> = loaded.people.iter().map(|p| p.id.clone()).collect();
        assert_eq!(ids.len(), 3);
    }

    #[test]
    fn changes_made_by_an_older_build_are_respected() {
        let mut s = v042();
        let mut p = People::load(&s);
        let mac = p.device(&k('a')).unwrap().0.id.clone();
        let sam = p.device(&k('b')).unwrap().0.id.clone();
        p.link(&k('c'), &sam).unwrap();
        p.store(&mut s).unwrap();
        // 0.4.2 forgets the Mac, blocks Sam's phone and trusts a new device.
        let (a, c, e) = (k('a'), k('c'), k('e'));
        s["saved"].as_object_mut().unwrap().remove(&a);
        s["saved"].as_object_mut().unwrap().remove(&c);
        s["saved"][&e] = "Desk".into();
        s["trusted"] = serde_json::json!([e.clone()]);
        s["blocked"][&c] = "Maya's iPhone".into();
        let p = People::load(&s);
        assert!(p.person(&mac).is_none());
        assert_eq!(p.incoming(&c, false), Arrival::Decline);
        assert_eq!(p.person(&sam).unwrap().devices.len(), 1);
        assert_eq!(p.incoming(&e, false), Arrival::Save);
    }

    #[test]
    fn tiers_bound_every_permission() {
        let mut p = People::load(&v042());
        let mac = p.device(&k('a')).unwrap().0.id.clone();
        let sam = p.device(&k('b')).unwrap().0.id.clone();
        for perm in [
            Perm::AutoAccept,
            Perm::AwayHold,
            Perm::Message,
            Perm::Interact,
            Perm::Clipboard,
        ] {
            assert!(
                p.set_permission(&sam, perm, true).is_err(),
                "known: {perm:?}"
            );
            assert!(p.set_permission(&sam, perm, false).is_ok());
        }
        assert!(p.set_permission(&mac, Perm::Clipboard, true).is_ok());
        p.set_tier(&sam, Tier::Trusted).unwrap();
        assert!(p.set_permission(&sam, Perm::Clipboard, true).is_err());
        assert!(p.may(&k('b'), What::Message) && p.may(&k('b'), What::Call));
        p.set_permission(&sam, Perm::Interact, false).unwrap();
        assert!(!p.may(&k('b'), What::Call));
        // One's own devices write to and call each other as friends do.
        assert!(p.may(&k('a'), What::Message) && p.may(&k('a'), What::Call));
        p.set_permission(&mac, Perm::Message, false).unwrap();
        assert!(!p.may(&k('a'), What::Message));
        assert!(p.may(&k('a'), What::Clipboard));

        // A hand-edited file cannot grant what the tier does not offer.
        p.set_tier(&sam, Tier::Known).unwrap();
        let i = p.people.iter().position(|x| x.id == sam).unwrap();
        p.people[i].perms = Permissions {
            auto_accept: true,
            away_hold: true,
            message: true,
            interact: true,
            clipboard: true,
        };
        assert_eq!(p.incoming(&k('b'), true), Arrival::Ask);
        assert!(!p.may(&k('b'), What::Message) && !p.may(&k('b'), What::Clipboard));
        assert!(!p.legacy().trusted.contains(&k('b')));

        // Strangers: asked, nothing else.
        let z = k('z');
        assert_eq!(p.incoming(&z, true), Arrival::Ask);
        for what in [
            What::Thumbnails,
            What::Notes,
            What::Message,
            What::Call,
            What::Clipboard,
        ] {
            assert!(!p.may(&z, what));
        }
        assert!(p.may(&k('b'), What::Thumbnails) && p.may(&k('b'), What::Notes));
        p.set_tier(&sam, Tier::Guest).unwrap();
        assert!(!p.may(&k('b'), What::Thumbnails));
    }

    #[test]
    fn away_hold_follows_tier_switch_and_pause() {
        let mut p = People::load(&v042());
        let sam = p.device(&k('b')).unwrap().0.id.clone();
        p.set_tier(&sam, Tier::Trusted).unwrap();
        assert_eq!(p.incoming(&k('b'), true), Arrival::Ask, "holding is opt-in");
        p.set_permission(&sam, Perm::AwayHold, true).unwrap();
        assert_eq!(p.incoming(&k('b'), false), Arrival::Ask);
        assert_eq!(p.incoming(&k('b'), true), Arrival::Hold);
        p.set_hold_paused(&sam, true).unwrap();
        assert_eq!(p.incoming(&k('b'), true), Arrival::Ask);
        p.set_hold_paused(&sam, false).unwrap();
        p.set_permission(&sam, Perm::AutoAccept, true).unwrap();
        assert_eq!(p.incoming(&k('b'), false), Arrival::Save);

        // A newly marked own device holds with one-click save.
        let mac = p.device(&k('a')).unwrap().0.id.clone();
        p.set_tier(&mac, Tier::Own).unwrap();
        assert_eq!(p.incoming(&k('a'), false), Arrival::Hold);
        assert!(!p.legacy().trusted.contains(&k('a')));
    }

    #[test]
    fn hold_quota_and_expiry() {
        let mut p = People::load(&v042());
        let sam = p.device(&k('b')).unwrap().0.id.clone();
        let b = k('b');
        assert_eq!(p.may_hold(&b, 1, 0, 0), Err(Refusal::NotAllowed));
        p.set_tier(&sam, Tier::Trusted).unwrap();
        p.set_permission(&sam, Perm::AwayHold, true).unwrap();
        assert_eq!(p.may_hold(&b, GB, GB, GB), Ok(()));
        assert_eq!(p.may_hold(&b, GB + 1, GB, GB), Err(Refusal::PersonFull));
        assert_eq!(p.may_hold(&b, u64::MAX, 0, 0), Err(Refusal::PersonFull));
        assert_eq!(p.may_hold(&b, GB, 0, 9 * GB + 1), Err(Refusal::AllFull));
        p.set_hold_paused(&sam, true).unwrap();
        assert_eq!(p.may_hold(&b, 1, 0, 0), Err(Refusal::NotAllowed));
        assert_eq!(p.may_hold(&k('z'), 1, 0, 0), Err(Refusal::NotAllowed));

        assert!(
            p.set_hold_limits(&sam, HOLD_TOTAL + 1, HOLD_EXPIRY_MS)
                .is_err()
        );
        assert!(p.set_hold_limits(&sam, GB, 0).is_err());
        assert!(!p.expired(&b, 0, HOLD_EXPIRY_MS - 1));
        assert!(p.expired(&b, 0, HOLD_EXPIRY_MS));
        p.set_hold_limits(&sam, GB, HOUR_MS).unwrap();
        assert!(p.expired(&b, 10, 10 + HOUR_MS));
        assert!(!p.expired(&b, 10, 5), "a clock going back never expires");
    }

    #[test]
    fn a_new_key_for_a_known_device_raises_a_warning_and_gains_nothing() {
        let mut p = People::load(&v042());
        let sam = p.device(&k('b')).unwrap().0.id.clone();
        p.set_tier(&sam, Tier::Trusted).unwrap();
        p.set_permission(&sam, Perm::AwayHold, true).unwrap();
        p.set_permission(&sam, Perm::AutoAccept, true).unwrap();
        let new = k('f');
        assert_eq!(p.pair(&new, " studio ", Kind::Computer), Paired::KeyChanged);
        assert_eq!(
            p.alerts(),
            vec![KeyChange {
                what: Change::Device,
                person: sam.clone(),
                name: "Sam".into(),
                old: k('b'),
                new: new.clone(),
            }]
        );
        // The old key keeps its trust; the new one has none.
        assert_eq!(p.incoming(&k('b'), false), Arrival::Save);
        assert_eq!(p.incoming(&new, true), Arrival::Ask);
        assert!(!p.may(&new, What::Message) && p.may_hold(&new, 1, 0, 0).is_err());
        assert!(!p.legacy().trusted.contains(&new));
        assert!(p.link(&new, &sam).is_err() && p.split(&new).is_err());
        // Pairing again changes nothing and repeats nothing.
        assert_eq!(p.pair(&new, "Studio", Kind::Computer), Paired::Updated);
        assert_eq!(p.alerts().len(), 1);
        // The warning survives a restart.
        let mut s = v042();
        p.store(&mut s).unwrap();
        let mut p = People::load(&s);
        assert_eq!(p.alerts().len(), 1);

        p.confirm_key_change(&new).unwrap();
        assert!(p.alerts().is_empty());
        assert!(p.device(&k('b')).is_none());
        assert_eq!(p.device(&new).unwrap().0.id, sam);
        assert_eq!(p.incoming(&new, false), Arrival::Save);
        assert!(p.confirm_key_change(&new).is_err());
    }

    #[test]
    fn rejecting_a_key_change_saves_someone_else() {
        let mut p = People::load(&v042());
        let new = k('g');
        assert_eq!(
            p.pair(&new, "Maya's iPhone", Kind::Phone),
            Paired::KeyChanged
        );
        let other = p.reject_key_change(&new).unwrap();
        let person = p.person(&other).unwrap();
        assert_eq!((person.tier, person.devices.len()), (Tier::Known, 1));
        assert!(p.alerts().is_empty());
        assert_eq!(p.device(&k('c')).unwrap().1.replaces, None);
        // Different kind or a guest never matches.
        assert_eq!(p.pair(&k('h'), "Studio", Kind::Phone), Paired::New);
        assert_eq!(p.pair(&k('i'), "", Kind::Computer), Paired::New);
        assert_eq!(p.device(&k('i')).unwrap().1.name, "Computer IIIIII");
    }

    #[test]
    fn identity_key_change_is_never_silent() {
        let mut p = People::load(&v042());
        let sam = p.device(&k('b')).unwrap().0.id.clone();
        p.set_tier(&sam, Tier::Trusted).unwrap();
        assert!(!p.present_root(&sam, "root-1").unwrap());
        assert!(!p.present_root(&sam, "root-1").unwrap());
        assert!(p.may(&k('b'), What::Message));
        assert!(p.present_root(&sam, "root-2").unwrap());
        assert_eq!(p.person(&sam).unwrap().root.as_deref(), Some("root-1"));
        assert_eq!(p.alerts()[0].what, Change::Root);
        assert_eq!(p.incoming(&k('b'), true), Arrival::Ask);
        assert!(!p.may(&k('b'), What::Message) && !p.may(&k('b'), What::Thumbnails));
        p.reject_root(&sam).unwrap();
        assert!(p.may(&k('b'), What::Message));
        p.present_root(&sam, "root-2").unwrap();
        p.confirm_root(&sam).unwrap();
        assert_eq!(p.person(&sam).unwrap().root.as_deref(), Some("root-2"));
        assert!(p.alerts().is_empty());
    }

    #[test]
    fn view_flags_only_devices_known_to_be_below_the_minimum() {
        let mut p = People::load(&v042());
        p.set_caps(&k('a'), ["0.4.1"]);
        p.set_caps(&k('b'), ["0.4.2"]);
        p.set_caps(&k('c'), ["pwa"]);
        let before = p.legacy();
        let view = p.view();
        let outdated: Vec<usize> = view.people.iter().map(|v| v.outdated.len()).collect();
        assert_eq!(outdated.iter().sum::<usize>(), 1, "only the 0.4.1 device");
        let flagged = view.people.iter().find(|v| !v.outdated.is_empty()).unwrap();
        assert!(flagged.outdated[0].contains("0.4.1") && flagged.outdated[0].contains("untouched"));
        // The same devices, by key, for the relay allowlist; nobody else.
        let keys: Vec<&String> = view.people.iter().flat_map(|v| &v.outdated_keys).collect();
        assert_eq!(keys, [&k('a')]);
        assert_eq!(flagged.outdated.len(), flagged.outdated_keys.len());
        assert_eq!(p.legacy(), before, "a notice changes nothing saved");
        assert!(p.device(&k('a')).is_some(), "the device is kept");
    }

    #[test]
    fn a_said_release_replaces_the_saved_one_and_survives_a_reload() {
        let mut p = People::load(&v042());
        // Migrated v0.4.2 devices start out labelled 0.4.2.
        assert!(p.device(&k('a')).unwrap().1.caps.contains("0.4.2"));
        assert!(p.hear_release(&k('a'), "0.5.0"));
        assert!(!p.hear_release(&k('a'), "0.5.0"), "nothing new");
        assert_eq!(
            p.device(&k('a')).unwrap().1.caps,
            BTreeSet::from(["0.5.0".to_owned()])
        );
        // Other labels stay; odd text and unknown keys change nothing.
        p.set_caps(&k('c'), ["pwa", "0.4.2"]);
        assert!(p.hear_release(&k('c'), "0.4.9"));
        assert_eq!(
            p.device(&k('c')).unwrap().1.caps,
            BTreeSet::from(["0.4.9".to_owned(), "pwa".to_owned()])
        );
        assert!(!p.hear_release(&k('c'), "v1"));
        assert!(!p.hear_release(&k('z'), "0.5.0"));
        let before = p.legacy();

        let mut v = v042();
        p.store(&mut v).unwrap();
        let back = People::load(&v);
        assert_eq!(
            back.device(&k('a')).unwrap().1.caps,
            p.device(&k('a')).unwrap().1.caps
        );
        assert_eq!(back.legacy(), before, "trust and saved devices unchanged");
    }

    #[test]
    fn grouping_devices_under_one_person() {
        let mut p = People::load(&v042());
        let mac = p.device(&k('a')).unwrap().0.id.clone();
        let sam = p.device(&k('b')).unwrap().0.id.clone();
        p.link(&k('c'), &mac).unwrap();
        assert_eq!(p.people.len(), 2);
        assert_eq!(p.incoming(&k('c'), false), Arrival::Save);
        let l = p.legacy();
        assert_eq!(l.saved.len(), 3, "grouping never drops a saved device");
        assert!(l.phones.contains(&k('c')));
        p.seen(&k('c'), Reach::Online, 50);
        p.seen(&k('c'), Reach::Away, 40);
        let me = p.person(&mac).unwrap();
        assert_eq!((me.last_seen(), me.devices[1].reach), (50, Reach::Away));
        p.set_caps(&k('c'), ["PWA", "0.5.0", "bad cap!", ""]);
        assert_eq!(
            p.device(&k('c')).unwrap().1.caps,
            BTreeSet::from(["0.5.0".to_owned(), "pwa".to_owned()])
        );

        let back = p.split(&k('c')).unwrap();
        assert_ne!(back, mac);
        assert_eq!(p.person(&back).unwrap().tier, Tier::Own);
        p.link(&k('c'), &sam).unwrap();
        assert_eq!(
            p.incoming(&k('c'), false),
            Arrival::Ask,
            "takes the new person's trust"
        );
        assert!(p.person(&back).is_none());

        p.set_muted(&sam, true).unwrap();
        assert!(p.quiet(&k('c')) && !p.quiet(&k('a')));
        p.revoke(&k('c')).unwrap();
        assert_eq!(p.incoming(&k('c'), false), Arrival::Decline);
        assert!(p.legacy().blocked.contains_key(&k('c')));
        p.remove_person(&sam).unwrap();
        assert_eq!(
            p.incoming(&k('b'), false),
            Arrival::Ask,
            "forgotten, not blocked"
        );
        assert_eq!(p.pair(&k('c'), "Maya's iPhone", Kind::Phone), Paired::New);
        assert!(!p.blocked.contains_key(&k('c')));
    }

    #[test]
    fn names_and_notes_are_cleaned() {
        let mut p = People::load(&v042());
        let sam = p.device(&k('b')).unwrap().0.id.clone();
        p.rename(&sam, "  Sam\u{0}\n ").unwrap();
        assert_eq!(p.person(&sam).unwrap().name, "Sam");
        assert!(p.rename(&sam, " \n").is_err());
        p.rename(&sam, &"x".repeat(500)).unwrap();
        assert_eq!(p.person(&sam).unwrap().name.len(), NAME);
        p.set_notes(&sam, &"n".repeat(5000)).unwrap();
        assert_eq!(p.person(&sam).unwrap().notes.len(), NOTES);
        p.set_color(&sam, "blue").unwrap();
        assert!(p.person(&sam).unwrap().color.is_empty());
        assert!(p.rename("nobody", "X").is_err());
    }

    fn act(p: &mut People, json: Value) -> Result<()> {
        p.apply(serde_json::from_value(json)?)
    }

    #[test]
    fn window_actions_parse_and_keep_every_rule() {
        let mut p = People::load(&v042());
        let sam = p.device(&k('b')).unwrap().0.id.clone();
        let mac = p.device(&k('a')).unwrap().0.id.clone();
        use serde_json::json;
        // A known contact cannot be given holding through the window either.
        assert!(
            act(
                &mut p,
                json!({"do":"permission","person":sam,"perm":"away-hold","on":true})
            )
            .is_err()
        );
        act(&mut p, json!({"do":"tier","person":sam,"tier":"trusted"})).unwrap();
        act(
            &mut p,
            json!({"do":"permission","person":sam,"perm":"away-hold","on":true}),
        )
        .unwrap();
        assert_eq!(p.incoming(&k('b'), true), Arrival::Hold);
        act(&mut p, json!({"do":"pause-hold","person":sam,"on":true})).unwrap();
        assert_eq!(p.incoming(&k('b'), true), Arrival::Ask);
        act(&mut p, json!({"do":"mute","person":sam,"on":true})).unwrap();
        assert!(p.quiet(&k('b')));
        act(
            &mut p,
            json!({"do":"hold-limits","person":sam,"quota":GB,"expiry_ms":HOUR_MS}),
        )
        .unwrap();
        assert_eq!(p.person(&sam).unwrap().hold_quota, GB);
        act(&mut p, json!({"do":"rename","person":sam,"name":"Sam R"})).unwrap();
        act(&mut p, json!({"do":"notes","person":sam,"notes":"Film"})).unwrap();
        act(&mut p, json!({"do":"color","person":sam,"color":"violet"})).unwrap();
        act(&mut p, json!({"do":"link","key":k('c'),"person":mac})).unwrap();
        act(&mut p, json!({"do":"split","key":k('c')})).unwrap();
        act(&mut p, json!({"do":"revoke","key":k('c')})).unwrap();
        assert_eq!(p.incoming(&k('c'), false), Arrival::Decline);
        act(&mut p, json!({"do":"remove","person":sam})).unwrap();
        assert!(p.device(&k('b')).is_none());

        // Unknown or malformed changes are refused, never guessed at.
        for bad in [
            json!({"do":"grant-everything","person":mac}),
            json!({"do":"tier","person":mac,"tier":"admin"}),
            json!({"do":"permission","person":mac,"perm":"root","on":true}),
            json!({"do":"mute","person":mac}),
            json!("tier"),
        ] {
            assert!(act(&mut p, bad.clone()).is_err(), "{bad}");
        }
        assert!(act(&mut p, json!({"do":"mute","person":"nobody","on":true})).is_err());
    }

    /// Settings sets the space held for everyone. It stays within bounds,
    /// brings any larger personal limit down to it, and survives a reload.
    #[test]
    fn the_total_hold_space_is_set_from_settings() {
        use serde_json::json;
        let mut p = People::load(&v042());
        let sam = p.device(&k('b')).unwrap().0.id.clone();
        act(&mut p, json!({"do":"tier","person":sam,"tier":"trusted"})).unwrap();
        act(
            &mut p,
            json!({"do":"permission","person":sam,"perm":"away-hold","on":true}),
        )
        .unwrap();
        assert_eq!(p.person(&sam).unwrap().hold_quota, HOLD_PER_PERSON);

        act(&mut p, json!({"do":"hold-total","total":GB})).unwrap();
        assert_eq!(p.hold_total, GB);
        assert_eq!(p.person(&sam).unwrap().hold_quota, GB);
        assert_eq!(p.may_hold(&k('b'), GB, 0, 0), Ok(()));
        assert_eq!(p.may_hold(&k('b'), 1, 0, GB), Err(Refusal::AllFull));
        // A personal limit above the new total is refused, not stored.
        assert!(
            act(
                &mut p,
                json!({"do":"hold-limits","person":sam,"quota":2 * GB,"expiry_ms":HOUR_MS})
            )
            .is_err()
        );

        // Raising the total again leaves personal limits where they are.
        act(&mut p, json!({"do":"hold-total","total":20 * GB})).unwrap();
        assert_eq!(p.person(&sam).unwrap().hold_quota, GB);

        // Out of range or malformed is refused and changes nothing.
        for bad in [
            json!({"do":"hold-total","total":0}),
            json!({"do":"hold-total","total":GB - 1}),
            json!({"do":"hold-total","total":HOLD_TOTAL * 100 + 1}),
            json!({"do":"hold-total","total":-1}),
            json!({"do":"hold-total"}),
        ] {
            assert!(act(&mut p, bad.clone()).is_err(), "{bad}");
        }
        assert_eq!(p.hold_total, 20 * GB);

        // Written and read back like every other setting.
        let mut settings = v042();
        p.store(&mut settings).unwrap();
        let again = People::load(&settings);
        assert_eq!(again.hold_total, 20 * GB);
        assert_eq!(again.person(&sam).unwrap().hold_quota, GB);
    }

    #[test]
    fn key_change_actions_resolve_the_warning() {
        use serde_json::json;
        let mut p = People::load(&v042());
        let sam = p.device(&k('b')).unwrap().0.id.clone();
        p.pair(&k('f'), "Studio", Kind::Computer);
        assert!(act(&mut p, json!({"do":"confirm-root","person":sam})).is_err());
        act(&mut p, json!({"do":"reject-key","key":k('f')})).unwrap();
        assert!(p.alerts().is_empty());
        p.pair(&k('g'), "Alex's MacBook", Kind::Computer);
        act(&mut p, json!({"do":"confirm-key","key":k('g')})).unwrap();
        assert!(p.alerts().is_empty() && p.device(&k('a')).is_none());
        p.present_root(&sam, "r1").unwrap();
        p.present_root(&sam, "r2").unwrap();
        act(&mut p, json!({"do":"reject-root","person":sam})).unwrap();
        assert_eq!(p.person(&sam).unwrap().root.as_deref(), Some("r1"));
    }

    #[test]
    fn the_view_reports_what_applies() {
        let mut p = People::load(&v042());
        let sam = p.device(&k('b')).unwrap().0.id.clone();
        p.pair(&k('f'), "Studio", Kind::Computer);
        let v = serde_json::to_value(p.view()).unwrap();
        let row = v["people"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["id"] == sam.as_str())
            .unwrap();
        assert_eq!(row["tier"], "known");
        assert_eq!(row["offered"]["away_hold"], false);
        assert_eq!(row["devices"][1]["replaces"], k('b').as_str());
        assert_eq!(v["alerts"][0]["what"], "device");
        assert_eq!(v["hold_total"], HOLD_TOTAL);
        let mac = v["people"]
            .as_array()
            .unwrap()
            .iter()
            .find(|r| r["tier"] == "own")
            .unwrap();
        assert_eq!(mac["effective"]["auto_accept"], true);
    }

    #[test]
    fn siblings_move_a_group_together() {
        let mut p = People::load(&v042());
        let mac = p.device(&k('a')).unwrap().0.id.clone();
        p.link(&k('c'), &mac).unwrap();
        assert_eq!(sorted(p.siblings(&k('c')).unwrap()), vec![k('a'), k('c')]);
        assert_eq!(p.siblings(&k('z')).unwrap(), vec![k('z')]);
        p.pair(&k('f'), "Studio", Kind::Computer);
        assert!(p.siblings(&k('f')).is_err());
        assert_eq!(p.siblings(&k('b')).unwrap(), vec![k('b')]);
    }

    #[test]
    fn reachability_checks_record_last_seen_without_constant_writes() {
        let mut s = v042();
        let mut p = People::load(&s);
        let t = 1_000_000_000_000;
        let trust = |p: &People| (p.incoming(&k('b'), true), p.may(&k('b'), What::Message));
        let before = trust(&p);

        assert!(
            p.observe(&k('b'), Reach::Online, t),
            "first sighting is written"
        );
        assert!(
            !p.observe(&k('b'), Reach::Online, t + 1000),
            "a quick recheck is not"
        );
        assert_eq!(p.device(&k('b')).unwrap().1.last_seen, t);
        assert!(p.observe(&k('b'), Reach::Online, t + SEEN_EVERY_MS));
        assert_eq!(p.device(&k('b')).unwrap().1.last_seen, t + SEEN_EVERY_MS);

        // Going out of reach is written once and keeps the last time it was seen.
        assert!(p.observe(&k('b'), Reach::Offline, t + 2 * SEEN_EVERY_MS));
        assert!(!p.observe(&k('b'), Reach::Offline, t + 3 * SEEN_EVERY_MS));
        let (sam, dev) = p.device(&k('b')).unwrap();
        assert_eq!(
            (dev.reach, dev.last_seen, sam.last_seen()),
            (Reach::Offline, t + SEEN_EVERY_MS, t + SEEN_EVERY_MS)
        );

        // A clock that went backwards never moves last-seen back.
        assert!(p.observe(&k('b'), Reach::Online, 5));
        assert_eq!(p.device(&k('b')).unwrap().1.last_seen, t + SEEN_EVERY_MS);

        // Unsaved or blocked keys are not recorded, and nothing gains trust.
        assert!(!p.observe(&k('z'), Reach::Online, t));
        assert!(!p.observe(&k('d'), Reach::Online, t));
        assert!(p.device(&k('z')).is_none() && p.device(&k('d')).is_none());
        assert_eq!(trust(&p), before);

        // It survives a restart, and the 0.4.2 lists are untouched.
        let flat = |s: &Value| {
            let mut l = Legacy::read(s);
            l.trusted.sort();
            l.phones.sort();
            l
        };
        let old = flat(&s);
        p.store(&mut s).unwrap();
        assert_eq!(flat(&s), old);
        let back = People::load(&s);
        assert_eq!(back.device(&k('b')).unwrap().1.last_seen, t + SEEN_EVERY_MS);
        assert_eq!(back, p);
    }
}
