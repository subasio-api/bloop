//! One exact action, for a person to approve.
use crate::{Denied, Id, LeaseId, Nonce, OpenCard, PeerKey, TouchCard, text};
use serde::{Deserialize, Serialize};

/// What a device asks for: a program and its arguments, one by one. There is
/// no form of this that a shell reads. Links are followed, so a program that acts
/// by the name of the link to it is run by its real name.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Action {
    pub program: String,
    pub args: Vec<String>,
    pub cwd: String,
}

impl Action {
    pub(crate) fn check_text(&self) -> Result<(), Denied> {
        text::path(&self.program)?;
        text::path(&self.cwd)?;
        text::args(&self.args)
    }
    /// The same with long texts cut, for the log.
    pub(crate) fn clipped(&self) -> Action {
        let mut args: Vec<_> = self.args.iter().take(8).map(|a| text::clip(a)).collect();
        if self.args.len() > args.len() {
            args.push(format!("... ({} arguments)", self.args.len()));
        }
        Action {
            program: text::clip(&self.program),
            args,
            cwd: text::clip(&self.cwd),
        }
    }
}

/// An action this computer is ready to do once, if a person signs exactly this.
/// Anybody can write one: it counts only while this computer waits for it, and
/// only with every field as this computer made it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ActionCard {
    /// The computer that will do it.
    pub host: PeerKey,
    /// The device that asked.
    pub peer: PeerKey,
    pub lease: LeaseId,
    pub nonce: Nonce,
    /// Seconds since 1970, by the clock of `host`.
    pub made_at: u64,
    pub expires_at: u64,
    /// The real path, and the BLAKE3 hash of the file there.
    pub program: String,
    pub program_hash: Id<32>,
    pub args: Vec<String>,
    /// The real path.
    pub cwd: String,
}

impl ActionCard {
    /// What is signed. After the first line, every field in the order above: ids
    /// as their bytes, numbers as 8 bytes, texts as their length in 4 bytes and
    /// then UTF-8, the arguments as their count in 4 bytes and then each. Numbers
    /// are big-endian. Two different cards never give the same bytes.
    ///
    /// The signer must build this from what it showed the person.
    pub fn signing_bytes(&self) -> Vec<u8> {
        let mut out = b"bloop/reach/card/1\n".to_vec();
        out.extend(self.host.bytes());
        out.extend(self.peer.bytes());
        out.extend(self.lease.0);
        out.extend(self.nonce.0);
        out.extend(self.made_at.to_be_bytes());
        out.extend(self.expires_at.to_be_bytes());
        put(&mut out, &self.program);
        out.extend(self.program_hash.0);
        out.extend((self.args.len() as u32).to_be_bytes());
        self.args.iter().for_each(|a| put(&mut out, a));
        put(&mut out, &self.cwd);
        out
    }
    /// The program, then each argument, then the folder, each in quotes and with
    /// anything but plain ASCII spelled out. Show a person this, not one line
    /// that reads like a command.
    pub fn shown(&self) -> Vec<String> {
        (std::iter::once(&self.program))
            .chain(&self.args)
            .chain([&self.cwd])
            .map(|t| text::shown(t))
            .collect()
    }
    pub(crate) fn action(&self) -> Action {
        Action {
            program: self.program.clone(),
            args: self.args.clone(),
            cwd: self.cwd.clone(),
        }
    }
}

/// What a person can sign: a command, a touch or an opening, and nothing from
/// outside.
pub trait Signable: sealed::Sealed {
    #[doc(hidden)]
    fn bytes_to_sign(&self) -> Vec<u8>;
}
mod sealed {
    pub trait Sealed {}
    impl Sealed for super::ActionCard {}
    impl Sealed for crate::TouchCard {}
    impl Sealed for crate::OpenCard {}
}
impl Signable for ActionCard {
    fn bytes_to_sign(&self) -> Vec<u8> {
        self.signing_bytes()
    }
}

/// What a lease waits to have signed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Card {
    Action(ActionCard),
    Touch(TouchCard),
    Open(OpenCard),
}
impl From<&OpenCard> for Card {
    fn from(c: &OpenCard) -> Card {
        Card::Open(c.clone())
    }
}
impl From<&ActionCard> for Card {
    fn from(c: &ActionCard) -> Card {
        Card::Action(c.clone())
    }
}
impl From<&TouchCard> for Card {
    fn from(c: &TouchCard) -> Card {
        Card::Touch(c.clone())
    }
}
impl Card {
    pub fn nonce(&self) -> Nonce {
        match self {
            Card::Action(c) => c.nonce,
            Card::Touch(c) => c.nonce,
            Card::Open(c) => c.nonce,
        }
    }
    pub fn expires_at(&self) -> u64 {
        match self {
            Card::Action(c) => c.expires_at,
            Card::Touch(c) => c.expires_at,
            Card::Open(c) => c.expires_at,
        }
    }
}

pub(crate) fn put(out: &mut Vec<u8>, text: &str) {
    out.extend((text.len() as u32).to_be_bytes());
    out.extend(text.as_bytes());
}
