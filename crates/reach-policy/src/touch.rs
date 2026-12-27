//! One exact touch of a window, for a person to approve.
use crate::card::{Signable, put};
use crate::{Denied, LeaseId, Nonce, PeerKey, text};
use serde::{Deserialize, Serialize};

const MOST_NAME: usize = 1200;
/// The most that one touch types.
pub const MOST_TYPED: usize = 500;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Act {
    /// A click on it.
    Press,
    /// A click on it, and then the text is typed.
    Write,
}
impl Act {
    pub const fn name(self) -> &'static str {
        match self {
            Act::Press => "press",
            Act::Write => "write",
        }
    }
}

/// What is to be touched, and how. All of its texts may have been chosen by
/// whoever made the window: they say what is meant and never decide anything.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Touching {
    pub window: u32,
    pub app: String,
    pub title: String,
    /// What it is, such as `button`, and what it is called.
    pub role: String,
    pub name: String,
    /// Where on the window, each from 0 to 65535.
    pub at: [u16; 2],
    pub act: Act,
    /// Only for [`Act::Write`].
    pub text: String,
}
impl Touching {
    pub(crate) fn check(&self) -> Result<(), Denied> {
        for t in [&self.app, &self.title, &self.role, &self.name] {
            if t.len() > MOST_NAME {
                return Err(Denied::Text);
            }
            text::visible(t)?;
        }
        // A person must be able to tell what it is.
        let named = !self.app.is_empty() && !self.role.is_empty();
        let typed = self.text.chars().count();
        let fits = match self.act {
            Act::Press => typed == 0,
            Act::Write => (1..=MOST_TYPED).contains(&typed),
        };
        if !named || !fits {
            return Err(Denied::Text);
        }
        text::visible(&self.text)
    }
}

/// A touch this computer is ready to do once, if a person signs exactly this.
/// As with an [`crate::ActionCard`], anybody can write one, and it counts only
/// while this computer waits for it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TouchCard {
    pub host: PeerKey,
    pub peer: PeerKey,
    pub lease: LeaseId,
    pub nonce: Nonce,
    pub made_at: u64,
    pub expires_at: u64,
    pub touch: Touching,
}
impl TouchCard {
    /// What is signed: a first line, then every field in the order above, as
    /// [`crate::ActionCard::signing_bytes`] writes them. The window and the two
    /// numbers of the place take 4 bytes each. The first line differs, so a
    /// signature for a touch is never one for a command.
    pub fn signing_bytes(&self) -> Vec<u8> {
        let mut out = b"bloop/reach/touch/1\n".to_vec();
        out.extend(self.host.bytes());
        out.extend(self.peer.bytes());
        out.extend(self.lease.0);
        out.extend(self.nonce.0);
        out.extend(self.made_at.to_be_bytes());
        out.extend(self.expires_at.to_be_bytes());
        let t = &self.touch;
        out.extend(t.window.to_be_bytes());
        for text in [&t.app, &t.title, &t.role, &t.name] {
            put(&mut out, text);
        }
        for n in t.at {
            out.extend(u32::from(n).to_be_bytes());
        }
        put(&mut out, t.act.name());
        put(&mut out, &t.text);
        out
    }
}
impl Signable for TouchCard {
    fn bytes_to_sign(&self) -> Vec<u8> {
        self.signing_bytes()
    }
}

/// Permission for exactly one signed touch. Whatever makes it must take this by
/// value, and there is no other way to get one than a person's signature.
#[derive(Debug)]
#[must_use]
pub struct TouchPermit(pub(crate) Touching);
impl TouchPermit {
    pub fn touch(&self) -> &Touching {
        &self.0
    }
}
