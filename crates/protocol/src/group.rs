//! Groups: who is in one, said by the device that made it.
//!
//! There is no server to ask, so the list is signed. Any member can hand it to
//! another one, also to somebody the maker has not met since. The id of a group
//! is worked out from its maker's key, so nobody else can make a list for it.
//!
//! Being in a group with someone allows them to write in that group and to join
//! its voice room. It allows nothing else.
use anyhow::{Result, ensure};
use iroh::{PublicKey, SecretKey, Signature};
use serde::{Deserialize, Serialize};

pub type GroupId = [u8; 16];

/// The most people in a group. Everybody sends to everybody, so this is also
/// how often a voice goes up one's own line.
pub const PEOPLE: usize = 8;
/// The most devices of one person.
pub const DEVICES: usize = 8;
/// The longest name of a group or a person, in characters.
pub const NAME: usize = 60;

#[derive(Clone, Serialize, Deserialize, Debug, PartialEq, Eq)]
pub struct Member {
    /// What the maker calls them. Whoever knows them better shows their own
    /// name for them.
    pub name: String,
    /// The [`List::turn`] in which they came. Whoever left at a turn is in again
    /// only when they were added after it.
    pub since: u32,
    pub devices: Vec<[u8; 32]>,
}
#[derive(Clone, Serialize, Deserialize, Debug, PartialEq, Eq)]
pub struct List {
    pub maker: [u8; 32],
    pub salt: [u8; 16],
    /// Counts the changes. The highest one holds.
    pub turn: u32,
    pub name: String,
    /// The maker is the first.
    pub people: Vec<Member>,
}
/// A list as it travels. Later versions add fields after [`List`], which this
/// one ignores but passes on, since it keeps the bytes.
#[derive(Clone, Serialize, Deserialize, Debug, PartialEq, Eq)]
pub struct Signed {
    pub list: Vec<u8>,
    pub signature: Vec<u8>,
}

/// What a person typed as a name, or what another device says one is.
pub fn name(text: &str) -> String {
    let plain: String = (text.chars())
        .filter(|c| !c.is_control() && !matches!(c, '\u{200e}' | '\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}'))
        .take(NAME)
        .collect();
    plain.trim().to_owned()
}
const SIGNING: &[u8] = b"bloop group list 1\0";

impl List {
    pub fn id(&self) -> GroupId {
        let mut h = blake3::Hasher::new_derive_key("bloop 2026 group id");
        h.update(&self.maker).update(&self.salt);
        h.finalize().as_bytes()[..16].try_into().expect("16 bytes")
    }
    /// The place of the person with this device.
    pub fn place(&self, device: &[u8; 32]) -> Option<usize> {
        self.people.iter().position(|m| m.devices.contains(device))
    }
    pub fn sign(&self, key: &SecretKey) -> Result<Signed> {
        ensure!(key.public().as_bytes() == &self.maker, "Not your group");
        let list = postcard::to_stdvec(self)?;
        let signature = key.sign(&[SIGNING, &list].concat()).to_bytes().to_vec();
        let signed = Signed { list, signature };
        ensure!(signed.open().as_ref() == Some(self), "Invalid group");
        Ok(signed)
    }
    fn sound(&self) -> bool {
        let named = |s: &str| !s.is_empty() && name(s) == s;
        let mut seen = std::collections::BTreeSet::new();
        named(&self.name)
            && (1..=PEOPLE).contains(&self.people.len())
            && self.people[0].devices.contains(&self.maker)
            && (self.people.iter()).all(|m| {
                named(&m.name)
                    && m.since <= self.turn
                    && (1..=DEVICES).contains(&m.devices.len())
                    && m.devices.iter().all(|d| seen.insert(*d))
            })
    }
}
impl Signed {
    /// The list, if its maker signed it and it makes sense.
    pub fn open(&self) -> Option<List> {
        // Eight people with eight devices are 2.5 KB.
        if self.list.len() > 8 * 1024 {
            return None;
        }
        let (list, _later) = postcard::take_from_bytes::<List>(&self.list).ok()?;
        let signature = Signature::from_bytes(self.signature.as_slice().try_into().ok()?);
        PublicKey::from_bytes(&list.maker)
            .ok()?
            .verify(&[SIGNING, &self.list].concat(), &signature)
            .ok()?;
        list.sound().then_some(list)
    }
}
#[cfg(test)]
mod tests {
    use super::*;

    fn key(n: u8) -> SecretKey {
        SecretKey::from_bytes(&[n; 32])
    }
    fn member(name: &str, devices: &[u8]) -> Member {
        Member {
            name: name.into(),
            since: 1,
            devices: devices
                .iter()
                .map(|n| *key(*n).public().as_bytes())
                .collect(),
        }
    }
    fn list() -> List {
        List {
            maker: *key(1).public().as_bytes(),
            salt: [5; 16],
            turn: 1,
            name: "Trip".into(),
            people: vec![member("Ada", &[1]), member("Ben", &[2, 3])],
        }
    }

    #[test]
    fn only_its_maker_says_who_is_in_a_group() {
        let signed = list().sign(&key(1)).unwrap();
        assert_eq!(signed.open(), Some(list()));
        assert!(list().sign(&key(2)).is_err());
        // Changed on the way.
        for i in [0, signed.list.len() - 1] {
            let mut bad = signed.clone();
            bad.list[i] ^= 1;
            assert_eq!(bad.open(), None);
        }
        let mut bad = signed.clone();
        bad.signature.pop();
        assert_eq!(bad.open(), None);
        // A list of the same name and salt by another person is another group.
        let theirs = List {
            maker: *key(2).public().as_bytes(),
            people: vec![member("Ben", &[2]), member("Ada", &[1])],
            ..list()
        };
        assert!(theirs.sign(&key(2)).is_ok());
        assert_ne!(theirs.id(), list().id());
        assert_eq!(list().id(), List { turn: 9, ..list() }.id());
    }

    #[test]
    fn a_list_that_makes_no_sense_is_none_even_when_signed() {
        let many = (0..9).map(|n| member("X", &[n + 10]));
        for people in [
            vec![],
            // Without its maker, a device twice, no name, no device, too many.
            vec![member("Ben", &[2])],
            vec![member("Ada", &[1]), member("Ben", &[1])],
            vec![member("Ada", &[1]), member("", &[2])],
            vec![member("Ada", &[1]), member("B\u{202e}en", &[2])],
            vec![member("Ada", &[1]), member("Ben", &[])],
            [vec![member("Ada", &[1])], many.collect()].concat(),
        ] {
            assert!(List { people, ..list() }.sign(&key(1)).is_err());
        }
        // From a later version: more follows.
        let l = postcard::to_stdvec(&(list(), 7u8)).unwrap();
        let signature = key(1).sign(&[SIGNING, &l].concat()).to_bytes().to_vec();
        assert_eq!(Signed { list: l, signature }.open(), Some(list()));
    }

    /// The lists that the phone's own checks use (web/e2e/phone-group.spec.ts),
    /// where no computer is there to make one.
    #[test]
    fn the_lists_of_the_phone_checks_are_real() {
        let first = List {
            salt: [7; 16],
            people: vec![
                member("Ada", &[1]),
                member("Ben", &[2]),
                member("Cam", &[3]),
            ],
            ..list()
        };
        let second = List {
            turn: 2,
            name: "Trip 2".into(),
            people: vec![member("Ada", &[1]), member("Cam", &[3])],
            ..first.clone()
        };
        let text = [first, second]
            .map(|l| {
                let s = l.sign(&key(1)).unwrap();
                let hex = |b: &[u8]| b.iter().map(|b| format!("{b:02x}")).collect::<String>();
                format!(
                    "{{\"group\":\"g:{}\",\"turn\":{},\"list\":\"{}\",\"signature\":\"{}\"}}",
                    hex(&l.id()),
                    l.turn,
                    hex(&s.list),
                    hex(&s.signature)
                )
            })
            .join(",\n");
        let text = format!("[\n{text}\n]\n");
        assert_eq!(include_str!("../tests/group-lists.json"), text);
    }
}
