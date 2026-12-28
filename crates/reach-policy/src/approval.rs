//! Whether a person's own key signed exactly this card, on the right page.
use crate::card::{Signable, put};
use crate::id::base64url;
use crate::{Denied, PeerKey, text};
use ring::{digest, signature as ring_signature};
use serde::{Deserialize, Serialize};

/// The page an approval is made on: `https://`, a host and maybe a port,
/// written as a browser writes it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Origin(String);

impl Origin {
    pub fn parse(origin: &str) -> Result<Origin, Denied> {
        let rest = (origin.strip_prefix("https://")).ok_or(Denied::InsecureOrigin)?;
        let (host, port) = match rest.split_once(':') {
            Some((host, port)) => (host, Some(port)),
            None => (rest, None),
        };
        let part = |p: &str| {
            !p.is_empty()
                && !p.starts_with('-')
                && !p.ends_with('-')
                && (p.bytes()).all(|b| matches!(b, b'a'..=b'z' | b'0'..=b'9' | b'-'))
        };
        // A browser leaves out 443 and any zero in front.
        let port_fits = port.is_none_or(|p| {
            p.parse::<u16>()
                .is_ok_and(|n| n != 0 && n != 443 && n.to_string() == p)
        });
        if host.len() > 253 || !host.split('.').all(part) || !port_fits {
            return Err(Denied::WrongOrigin);
        }
        Ok(Origin(origin.into()))
    }
    /// What stands here for a key that no page made.
    pub fn computer() -> Origin {
        Origin("bloop".into())
    }
    pub fn as_str(&self) -> &str {
        &self.0
    }
    fn host(&self) -> &str {
        let rest = self.0.strip_prefix("https://").unwrap_or_default();
        rest.split(':').next().unwrap_or_default()
    }
    /// The origin an approval names must be this one, to the letter.
    fn is(&self, named: &str) -> Result<(), Denied> {
        if !named.starts_with("https://") {
            return Err(Denied::InsecureOrigin);
        }
        match named == self.0 {
            true => Ok(()),
            false => Err(Denied::WrongOrigin),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PublicKey {
    /// An uncompressed point: 4, then x and y.
    P256([u8; 65]),
    Ed25519([u8; 32]),
}

impl PublicKey {
    fn check(&self) -> Result<(), Denied> {
        let fits = match self {
            PublicKey::P256(point) => point[0] == 4,
            // A weak key accepts signatures that nobody made.
            PublicKey::Ed25519(key) => {
                ed25519_dalek::VerifyingKey::from_bytes(key).is_ok_and(|k| !k.is_weak())
            }
        };
        fits.then_some(()).ok_or(Denied::BadGrant)
    }
    fn verify(&self, kind: KeyKind, message: &[u8], signature: &[u8]) -> Result<(), Denied> {
        let good = match self {
            PublicKey::P256(point) => {
                // Passkeys sign in DER, WebCrypto as two plain numbers.
                let form = match kind {
                    KeyKind::Passkey => &ring_signature::ECDSA_P256_SHA256_ASN1,
                    KeyKind::WebCrypto | KeyKind::Computer => {
                        &ring_signature::ECDSA_P256_SHA256_FIXED
                    }
                };
                ring_signature::UnparsedPublicKey::new(form, point)
                    .verify(message, signature)
                    .is_ok()
            }
            PublicKey::Ed25519(key) => ed25519_dalek::VerifyingKey::from_bytes(key)
                .ok()
                .zip(ed25519_dalek::Signature::from_slice(signature).ok())
                .is_some_and(|(key, s)| key.verify_strict(message, &s).is_ok()),
        };
        good.then_some(()).ok_or(Denied::BadSignature)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum KeyKind {
    /// A passkey. The browser itself says which page asked.
    Passkey,
    /// A key a page made with WebCrypto. The page says that the key cannot be
    /// read and which page it is: this computer cannot check either, only that
    /// the key it was given at the start signed.
    WebCrypto,
    /// A key that Bloop on another computer keeps and uses only after the system
    /// there asked who is there. That it asked is what that computer says.
    Computer,
}

/// A key whose signature counts as a person's approval.
#[derive(Clone, Debug)]
pub struct ApproverKey {
    /// For a passkey, its credential id.
    pub id: Vec<u8>,
    pub kind: KeyKind,
    pub key: PublicKey,
    pub origin: Origin,
}

/// An approver with what it last counted to.
#[derive(Debug)]
pub(crate) struct Approver {
    pub key: ApproverKey,
    count: u32,
}

/// A signature over one card, as it comes from the signer.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "kebab-case", deny_unknown_fields)]
pub enum Approval {
    /// A WebAuthn assertion whose challenge is [`Approval::challenge`].
    Passkey {
        #[serde(with = "base64url")]
        id: Vec<u8>,
        #[serde(with = "base64url")]
        client_data: Vec<u8>,
        #[serde(with = "base64url")]
        authenticator_data: Vec<u8>,
        #[serde(with = "base64url")]
        signature: Vec<u8>,
    },
    /// A signature over [`Approval::web_crypto_bytes`].
    WebCrypto {
        #[serde(with = "base64url")]
        id: Vec<u8>,
        origin: String,
        #[serde(with = "base64url")]
        signature: Vec<u8>,
    },
    /// A signature over [`Approval::computer_bytes`].
    Computer {
        #[serde(with = "base64url")]
        id: Vec<u8>,
        #[serde(with = "base64url")]
        signature: Vec<u8>,
    },
}

/// What the browser says about a passkey's signature.
#[derive(Deserialize)]
struct ClientData {
    #[serde(rename = "type")]
    what: String,
    challenge: String,
    origin: String,
    #[serde(rename = "crossOrigin", default)]
    cross_origin: Option<bool>,
    #[serde(rename = "topOrigin", default)]
    top_origin: Option<String>,
}

fn sha256(bytes: &[u8]) -> [u8; 32] {
    let mut out = [0; 32];
    out.copy_from_slice(digest::digest(&digest::SHA256, bytes).as_ref());
    out
}

impl Approval {
    /// What a passkey is asked to sign: SHA-256 of the card's signing bytes.
    pub fn challenge(card: &impl Signable) -> [u8; 32] {
        sha256(&card.bytes_to_sign())
    }
    /// What a WebCrypto key signs: a first line, the length of the origin in 4
    /// bytes, the origin, then the card's signing bytes.
    pub fn web_crypto_bytes(card: &impl Signable, origin: &str) -> Vec<u8> {
        let mut out = b"bloop/reach/webcrypto/1\n".to_vec();
        put(&mut out, origin);
        out.extend(card.bytes_to_sign());
        out
    }
    /// What another computer signs: a first line, then the card's signing bytes.
    pub fn computer_bytes(card: &impl Signable) -> Vec<u8> {
        let mut out = b"bloop/reach/computer/1\n".to_vec();
        out.extend(card.bytes_to_sign());
        out
    }
}

impl Approver {
    pub fn new(key: ApproverKey) -> Result<Approver, Denied> {
        key.key.check()?;
        if key.id.is_empty() || key.id.len() > 1023 {
            return Err(Denied::BadGrant);
        }
        Ok(Approver { key, count: 0 })
    }
    /// A device must not approve with the key it connects with.
    pub fn is_device(&self, peer: &PeerKey) -> bool {
        self.key.key == PublicKey::Ed25519(*peer.bytes())
    }
}

/// Finds the approver of this approval, if it is good for this card.
pub(crate) fn verify<'a>(
    approvers: &'a mut [Approver],
    card: &impl Signable,
    approval: &Approval,
) -> Result<&'a ApproverKey, Denied> {
    let (kind, id) = match approval {
        Approval::Passkey { id, .. } => (KeyKind::Passkey, id),
        Approval::WebCrypto { id, .. } => (KeyKind::WebCrypto, id),
        Approval::Computer { id, .. } => (KeyKind::Computer, id),
    };
    let approver = (approvers.iter_mut())
        .find(|a| a.key.kind == kind && a.key.id == *id)
        .ok_or(Denied::UnknownKey)?;
    let key = &approver.key;
    match approval {
        Approval::Computer { signature, .. } => {
            (key.key).verify(kind, &Approval::computer_bytes(card), signature)?;
        }
        Approval::WebCrypto {
            origin, signature, ..
        } => {
            key.origin.is(origin)?;
            let message = Approval::web_crypto_bytes(card, origin);
            key.key.verify(kind, &message, signature)?;
        }
        Approval::Passkey {
            client_data,
            authenticator_data,
            signature,
            ..
        } => {
            if client_data.len() > text::MOST_ARG || authenticator_data.len() > text::MOST_ARG {
                return Err(Denied::BadSignature);
            }
            let client: ClientData =
                serde_json::from_slice(client_data).map_err(|_| Denied::BadSignature)?;
            key.origin.is(&client.origin)?;
            if client.cross_origin == Some(true) || client.top_origin.is_some() {
                return Err(Denied::WrongOrigin);
            }
            if client.what != "webauthn.get"
                || client.challenge != base64url::encode(&Approval::challenge(card))
            {
                return Err(Denied::BadSignature);
            }
            // Hash of the host, flags, count; more only if a flag says so.
            let (Some(host), Some(&flags), Some(count)) = (
                authenticator_data.get(..32),
                authenticator_data.get(32),
                authenticator_data.get(33..37),
            ) else {
                return Err(Denied::BadSignature);
            };
            const PRESENT: u8 = 1;
            const CHECKED: u8 = 4;
            const MORE: u8 = 0x40 | 0x80;
            if host != sha256(key.origin.host().as_bytes()) {
                return Err(Denied::WrongOrigin);
            }
            if (authenticator_data.len() > 37) != (flags & MORE != 0) {
                return Err(Denied::BadSignature);
            }
            if flags & PRESENT == 0 || flags & CHECKED == 0 {
                return Err(Denied::PersonNotChecked);
            }
            let mut message = authenticator_data.clone();
            message.extend(sha256(client_data));
            key.key.verify(kind, &message, signature)?;
            let count = u32::from_be_bytes(count.try_into().map_err(|_| Denied::Broken)?);
            // Passkeys that several devices share always say 0.
            if (count, approver.count) != (0, 0) && count <= approver.count {
                return Err(Denied::CopiedPasskey);
            }
            approver.count = count;
        }
    }
    Ok(&approver.key)
}
