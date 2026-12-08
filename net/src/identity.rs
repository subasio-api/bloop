//! Who this install is (a long-term Ed25519 identity key) and the separate iroh endpoint key
//! it uses on the network, replaced every day so relays cannot link sessions over time.

use std::fmt;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use iroh::{PublicKey, SecretKey, Signature};

use crate::keystore::StoreError;
use crate::vault::{Place, Vault};

const IDENTITY: &str = "identity";
const ENDPOINT: &str = "endpoint";
/// First byte of every stored key, so a later format can tell old records apart.
const FORMAT: u8 = 1;

/// How long an endpoint key is used before a new one replaces it.
pub const ENDPOINT_KEY_LIFETIME: Duration = Duration::from_secs(24 * 60 * 60);
/// A key dated this far ahead of the clock is still taken as current (clocks get corrected).
const CLOCK_SLACK: Duration = Duration::from_secs(5 * 60);

#[derive(Debug)]
pub enum KeyError {
    /// Neither the OS key store nor the fallback could be used.
    Store(StoreError),
    /// A stored identity key is unreadable. It is never replaced by itself: that would make
    /// this install a stranger to every contact.
    Corrupt,
}

impl fmt::Display for KeyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Store(err) => write!(f, "key store: {err}"),
            Self::Corrupt => f.write_str("the stored identity key is unreadable"),
        }
    }
}

impl std::error::Error for KeyError {}

impl From<StoreError> for KeyError {
    fn from(err: StoreError) -> Self {
        Self::Store(err)
    }
}

/// How a key was obtained this time.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Origin {
    Created,
    Loaded,
    /// Loaded from the fallback and moved into the OS key store.
    Migrated,
}

/// This install's long-term identity: who it is to its contacts. Kept apart from the endpoint
/// key, so the network never sees it.
pub struct IdentityKey {
    key: SecretKey,
    pub place: Place,
    pub origin: Origin,
}

impl IdentityKey {
    /// Loads the identity key, or creates one on first run.
    pub fn load_or_create(vault: &Vault) -> Result<Self, KeyError> {
        if let Some(found) = vault.read(IDENTITY)? {
            let key = decode_identity(&found.secret).ok_or(KeyError::Corrupt)?;
            let origin = if found.migrated { Origin::Migrated } else { Origin::Loaded };
            return Ok(Self { key, place: found.place, origin });
        }
        let key = SecretKey::generate();
        let mut record = vec![FORMAT];
        record.extend_from_slice(&key.to_bytes());
        let place = vault.write(IDENTITY, &record)?;
        record.fill(0);
        Ok(Self { key, place, origin: Origin::Created })
    }

    pub fn public(&self) -> PublicKey {
        self.key.public()
    }

    pub fn sign(&self, message: &[u8]) -> Signature {
        self.key.sign(message)
    }
}

fn decode_identity(record: &[u8]) -> Option<SecretKey> {
    match record {
        [FORMAT, key @ ..] => Some(SecretKey::from_bytes(key.try_into().ok()?)),
        _ => None,
    }
}

/// The key the iroh endpoint runs under today.
pub struct EndpointKey {
    key: SecretKey,
    pub created: SystemTime,
    pub origin: Origin,
}

impl EndpointKey {
    /// Today's endpoint key: the stored one while it is younger than [`ENDPOINT_KEY_LIFETIME`],
    /// otherwise a new one, which replaces it. An unreadable record is simply replaced.
    pub fn current(
        vault: &Vault,
        identity: &IdentityKey,
        now: SystemTime,
    ) -> Result<Self, KeyError> {
        if let Some(found) = vault.read(ENDPOINT)? {
            let current = decode_endpoint(&found.secret)
                .filter(|(created, key)| fresh(*created, now) && key.public() != identity.public());
            if let Some((created, key)) = current {
                let origin = if found.migrated { Origin::Migrated } else { Origin::Loaded };
                return Ok(Self { key, created, origin });
            }
        }
        let key = SecretKey::generate();
        let created = UNIX_EPOCH + Duration::from_secs(unix_seconds(now));
        let mut record = vec![FORMAT];
        record.extend_from_slice(&unix_seconds(created).to_le_bytes());
        record.extend_from_slice(&key.to_bytes());
        vault.write(ENDPOINT, &record)?;
        record.fill(0);
        Ok(Self { key, created, origin: Origin::Created })
    }

    /// For [`iroh::endpoint::Builder::secret_key`].
    pub fn secret_key(&self) -> SecretKey {
        self.key.clone()
    }

    pub fn public(&self) -> PublicKey {
        self.key.public()
    }

    /// When the next call to [`EndpointKey::current`] replaces it.
    pub fn replaced_at(&self) -> SystemTime {
        self.created + ENDPOINT_KEY_LIFETIME
    }
}

fn decode_endpoint(record: &[u8]) -> Option<(SystemTime, SecretKey)> {
    let [FORMAT, rest @ ..] = record else { return None };
    if rest.len() != 8 + 32 {
        return None;
    }
    let (seconds, key) = rest.split_at(8);
    let created = UNIX_EPOCH + Duration::from_secs(u64::from_le_bytes(seconds.try_into().ok()?));
    Some((created, SecretKey::from_bytes(key.try_into().ok()?)))
}

fn fresh(created: SystemTime, now: SystemTime) -> bool {
    match now.duration_since(created) {
        Ok(age) => age < ENDPOINT_KEY_LIFETIME,
        Err(ahead) => ahead.duration() <= CLOCK_SLACK,
    }
}

fn unix_seconds(time: SystemTime) -> u64 {
    time.duration_since(UNIX_EPOCH).map_or(0, |since| since.as_secs())
}
