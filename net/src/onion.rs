//! An onion service that only the owner's contacts can find (Tor's restricted discovery).
//!
//! The service's descriptor (its introduction points) is encrypted to each contact's discovery
//! key, so someone who learns the `.onion` address alone cannot even start a connection. That is
//! a guard against unwanted traffic, not the lock on the door: who may send is still decided by
//! the per-connection proof inside the stream (`auth.rs`), as on every other path.

use std::pin::Pin;
use std::sync::Arc;

use arti_client::DataStream;
use n0_future::{Stream, StreamExt};
use safelog::DisplayRedacted;
use tor_cell::relaycell::msg::{Connected, End};
use tor_hscrypto::pk::{HsClientDescEncKey, HsClientDescEncSecretKey, HsId};
use tor_hsservice::config::OnionServiceConfigBuilder;
use tor_hsservice::config::restricted_discovery::HsClientNickname;
use tor_hsservice::status::State;
use tor_hsservice::{HsNickname, RunningOnionService, StreamRequest};
use tor_llcrypto::pk::curve25519;
use tor_proto::stream::IncomingStreamRequest;
use zeroize::Zeroizing;

use crate::tor::{ONION_PORT, TorError};

/// The most contacts one service lists. Every listed key adds to the descriptor, which Tor caps
/// near 50 kB; Arti suggests at most 160.
pub const MAX_DISCOVERY_KEYS: usize = 160;

/// What a discovery secret derived from a pair secret is for ([`DiscoverySecret::for_pair`]).
const DISCOVERY_CONTEXT: &[u8] = b"bloop onion discovery v1";

/// A contact's secret for finding one owner's onion service (Tor's `KS_hsc_desc_enc`, X25519).
pub struct DiscoverySecret(Zeroizing<[u8; 32]>);

/// What the owner's service lists so that contact can find it (the public half).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DiscoveryKey(HsClientDescEncKey);

impl DiscoverySecret {
    /// A new random secret.
    pub fn random() -> Self {
        let mut bytes = Zeroizing::new([0u8; 32]);
        getrandom::fill(bytes.as_mut()).expect("the OS random source");
        Self(bytes)
    }

    /// A secret from 32 bytes (for example derived from a pair secret).
    pub fn from_bytes(bytes: [u8; 32]) -> Self {
        Self(Zeroizing::new(bytes))
    }

    /// The secret for finding `owner`'s onion service, derived from the pair secret `owner` and
    /// the finder share: the owner lists its public half, the finder holds it, and nobody else
    /// can work out either. Each side of a pair gets its own (the owner's identity is in it).
    pub fn for_pair(pair_secret: &[u8; 32], owner: &iroh::PublicKey) -> Self {
        let mut bytes = Zeroizing::new([0u8; 32]);
        let mut info = Vec::with_capacity(DISCOVERY_CONTEXT.len() + 32);
        info.extend_from_slice(DISCOVERY_CONTEXT);
        info.extend_from_slice(owner.as_bytes());
        hkdf::Hkdf::<sha2::Sha256>::new(None, pair_secret).expand(&info, bytes.as_mut()).expect("32 bytes");
        Self(bytes)
    }

    /// Its public half, for the owner's service.
    pub fn public(&self) -> DiscoveryKey {
        DiscoveryKey(HsClientDescEncKey::from(&self.secret()))
    }

    pub(crate) fn secret(&self) -> HsClientDescEncSecretKey {
        HsClientDescEncSecretKey::from(curve25519::StaticSecret::from(*self.0))
    }
}

impl DiscoveryKey {
    /// The key in Tor's `descriptor:x25519:<base32>` form.
    pub fn to_tor_string(&self) -> String {
        self.0.to_string()
    }
}

/// A running onion service and the streams contacts open to it.
pub struct OnionService {
    running: Arc<RunningOnionService>,
    requests: Pin<Box<dyn Stream<Item = StreamRequest> + Send>>,
    address: String,
    nickname: String,
}

/// Changes whom a running onion service lists, without restarting it: same address, same
/// streams, a new descriptor published for the new list (item 26).
#[derive(Clone)]
pub struct Listing {
    running: Arc<RunningOnionService>,
    nickname: String,
}

impl Listing {
    /// From now on the service is findable with exactly `contacts`' secrets. With none, it lists
    /// one key whose secret was never kept, so nobody can find it. A list too long is refused and
    /// the old one stays.
    pub fn set(&self, contacts: &[DiscoveryKey]) -> Result<(), TorError> {
        let nobody = [DiscoverySecret::random().public()];
        let contacts = if contacts.is_empty() { &nobody[..] } else { contacts };
        let config = service_config(&self.nickname, contacts)?;
        self.running
            .reconfigure(config, arti_client::config::Reconfigure::AllOrNothing)
            .map_err(|error| TorError::Config(error.to_string()))
    }
}

impl OnionService {
    pub(crate) fn launch(
        client: &arti_client::TorClient<tor_rtcompat::PreferredRuntime>,
        nickname: &str,
        contacts: &[DiscoveryKey],
    ) -> Result<Self, TorError> {
        let config = service_config(nickname, contacts)?;
        let (running, requests) = client
            .launch_onion_service(config)
            .map_err(TorError::Arti)?
            .ok_or_else(|| TorError::Service("the service is turned off".into()))?;
        let address = running
            .onion_address()
            .map(|id| onion_name(&id))
            .ok_or_else(|| TorError::Service("no onion address".into()))?;
        let requests = Box::pin(tor_hsservice::handle_rend_requests(requests));
        Ok(Self { running, requests, address, nickname: nickname.to_owned() })
    }

    /// A handle that changes whom this service lists while it runs.
    pub fn listing(&self) -> Listing {
        Listing { running: self.running.clone(), nickname: self.nickname.clone() }
    }

    /// The `.onion` address, for the contacts' sealed records only.
    pub fn address(&self) -> &str {
        &self.address
    }

    /// The service's 32-byte id (what the Tor transport's addresses carry).
    pub fn id(&self) -> [u8; 32] {
        let id: HsId = self.address.parse().expect("an address this service made");
        *id.as_ref()
    }

    /// Waits until the service's descriptor is published and it can be reached.
    pub async fn reachable(&self) -> Result<(), TorError> {
        let mut events = self.running.status_events();
        let mut state = self.running.status().state();
        loop {
            match state {
                State::Running | State::DegradedReachable => return Ok(()),
                // `Shutdown` is also the state just after launch, before the first report.
                State::Broken => return Err(TorError::Service("the service broke".into())),
                _ => {}
            }
            state = events
                .next()
                .await
                .ok_or_else(|| TorError::Service("status ended".into()))?
                .state();
        }
    }

    /// The next stream a contact opens to Bloop's port. Streams to any other port are refused.
    /// `None` once the service has stopped.
    pub async fn accept(&mut self) -> Option<DataStream> {
        while let Some(request) = self.requests.next().await {
            let ours = matches!(
                request.request(),
                IncomingStreamRequest::Begin(begin) if begin.port().get() == ONION_PORT
            );
            if !ours {
                let _ = request.reject(End::new_misc()).await;
                continue;
            }
            match request.accept(Connected::new_empty()).await {
                Ok(stream) => return Some(stream),
                Err(error) => tracing::debug!(%error, "onion stream lost while accepting"),
            }
        }
        None
    }
}

/// The service's settings: restricted discovery, listing exactly `contacts`.
fn service_config(
    nickname: &str,
    contacts: &[DiscoveryKey],
) -> Result<tor_hsservice::OnionServiceConfig, TorError> {
    if contacts.is_empty() {
        return Err(TorError::Service("no contact to serve".into()));
    }
    if contacts.len() > MAX_DISCOVERY_KEYS {
        return Err(TorError::Service(format!(
            "{} contacts, at most {MAX_DISCOVERY_KEYS}",
            contacts.len()
        )));
    }
    let nickname = HsNickname::new(nickname.to_owned())
        .map_err(|error| TorError::Config(error.to_string()))?;
    let mut builder = OnionServiceConfigBuilder::default();
    builder.nickname(nickname);
    let discovery = builder.restricted_discovery();
    discovery.enabled(true);
    for (index, key) in contacts.iter().enumerate() {
        let name: HsClientNickname = format!("contact-{index}")
            .parse()
            .map_err(|error: tor_persist::slug::BadSlug| TorError::Config(error.to_string()))?;
        discovery.static_keys().access().push((name, key.0.clone()));
    }
    builder.build().map_err(|error| TorError::Config(error.to_string()))
}

/// `<56 base32 letters>.onion`.
pub(crate) fn onion_name(id: &HsId) -> String {
    id.display_unredacted().to_string()
}

/// The 32-byte id of a v3 `.onion` address (what the Tor transport's addresses carry, and what
/// [`crate::TorPaths::new`] takes for the app's own service).
pub fn onion_id(address: &str) -> Option<[u8; 32]> {
    address.parse::<HsId>().ok().map(|id| *id.as_ref())
}

/// The `.onion` address of the service with this id ([`onion_id`] the other way).
pub fn onion_address(id: [u8; 32]) -> String {
    onion_name(&HsId::from(id))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn both_sides_of_a_pair_derive_the_same_discovery_key_and_nobody_else_does() {
        let (alice, bob) = (iroh::SecretKey::from_bytes(&[1; 32]).public(), iroh::SecretKey::from_bytes(&[2; 32]).public());
        let pair = [9; 32];
        // Bob finds Alice's service with this secret; Alice lists its public half.
        let bob_holds = DiscoverySecret::for_pair(&pair, &alice);
        assert_eq!(bob_holds.public(), DiscoverySecret::for_pair(&pair, &alice).public());
        assert_ne!(bob_holds.public(), DiscoverySecret::for_pair(&pair, &bob).public(), "each owner's service has its own key");
        assert_ne!(bob_holds.public(), DiscoverySecret::for_pair(&[8; 32], &alice).public(), "another pair, another key");
    }

    #[test]
    fn an_onion_address_and_its_id_go_both_ways() {
        let address = "duckduckgogg42xjoc72x3sjasowoarfbgcmvfimaftt6twagswzczad.onion";
        let id = onion_id(address).expect("a v3 address");
        assert_eq!(onion_address(id), address);
    }

    #[test]
    fn a_secret_gives_the_same_public_key_each_time() {
        let secret = DiscoverySecret::from_bytes([7; 32]);
        assert_eq!(secret.public(), DiscoverySecret::from_bytes([7; 32]).public());
        assert_ne!(secret.public(), DiscoverySecret::random().public());
        assert!(secret.public().to_tor_string().starts_with("descriptor:x25519:"));
    }

    #[test]
    fn the_service_lists_each_contact_and_nobody_else() {
        let keys: Vec<_> = (0..3).map(|_| DiscoverySecret::random().public()).collect();
        let config = service_config("bloop", &keys).expect("valid");
        assert!(*config.restricted_discovery().enabled());
        let listed: Vec<_> = config
            .restricted_discovery()
            .static_keys()
            .as_ref()
            .iter()
            .map(|(_, key)| key.clone())
            .collect();
        assert_eq!(listed, keys.iter().map(|k| k.0.clone()).collect::<Vec<_>>());
    }

    #[test]
    fn an_open_or_oversized_service_is_refused() {
        assert!(matches!(service_config("bloop", &[]), Err(TorError::Service(_))));
        let many: Vec<_> =
            (0..=MAX_DISCOVERY_KEYS).map(|_| DiscoverySecret::random().public()).collect();
        assert!(matches!(service_config("bloop", &many), Err(TorError::Service(_))));
        let one = [DiscoverySecret::random().public()];
        assert!(matches!(service_config("not a nickname!", &one), Err(TorError::Config(_))));
    }
}
