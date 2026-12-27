use crate::Denied;
use ring::rand::SecureRandom as _;
use serde::{Deserialize, Deserializer, Serialize, Serializer, de::Error as _};
use std::fmt;

/// `N` bytes, written as lowercase hexadecimal.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub struct Id<const N: usize>(pub [u8; N]);

pub type LeaseId = Id<16>;
pub type Nonce = Id<32>;

impl<const N: usize> Id<N> {
    pub(crate) fn random() -> Result<Self, Denied> {
        let mut bytes = [0; N];
        (ring::rand::SystemRandom::new().fill(&mut bytes)).map_err(|_| Denied::Broken)?;
        Ok(Id(bytes))
    }
    /// Only the one way of writing it that [`fmt::Display`] uses.
    pub fn parse(text: &str) -> Option<Self> {
        let digit = |c: u8| match c {
            b'0'..=b'9' => Some(c - b'0'),
            b'a'..=b'f' => Some(c - b'a' + 10),
            _ => None,
        };
        let text = text.as_bytes();
        if text.len() != N * 2 {
            return None;
        }
        let mut bytes = [0; N];
        for (byte, pair) in bytes.iter_mut().zip(text.as_chunks::<2>().0) {
            *byte = digit(pair[0])? << 4 | digit(pair[1])?;
        }
        Some(Id(bytes))
    }
}
impl<const N: usize> fmt::Display for Id<N> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.iter().try_for_each(|b| write!(f, "{b:02x}"))
    }
}
impl<const N: usize> fmt::Debug for Id<N> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        fmt::Display::fmt(self, f)
    }
}
impl<const N: usize> Serialize for Id<N> {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}
impl<'de, const N: usize> Deserialize<'de> for Id<N> {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Self, D::Error> {
        Id::parse(&String::deserialize(d)?).ok_or_else(|| D::Error::custom("not an id"))
    }
}

/// The public key a device proved it has when it connected. Take it from the
/// connection, never from what the device says.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct PeerKey(pub Id<32>);

impl PeerKey {
    pub const fn new(bytes: [u8; 32]) -> Self {
        PeerKey(Id(bytes))
    }
    pub const fn bytes(&self) -> &[u8; 32] {
        &self.0.0
    }
}

/// Bytes in JSON as unpadded base64url, as browsers write them.
pub(crate) mod base64url {
    use super::*;
    use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
    pub fn encode(bytes: &[u8]) -> String {
        URL_SAFE_NO_PAD.encode(bytes)
    }
    pub fn serialize<S: Serializer>(bytes: &[u8], s: S) -> Result<S::Ok, S::Error> {
        s.serialize_str(&encode(bytes))
    }
    pub fn deserialize<'de, D: Deserializer<'de>>(d: D) -> Result<Vec<u8>, D::Error> {
        (URL_SAFE_NO_PAD.decode(String::deserialize(d)?)).map_err(D::Error::custom)
    }
}
