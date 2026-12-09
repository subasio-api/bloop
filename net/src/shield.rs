//! Trust enforced (C10, item 52): an Untrusted contact gets only Tor and Nearby, and never this
//! device's IP address (`docs/connectivity.md`, "Trust levels decide the mode").
//!
//! The app runs two endpoints. The open one has every transport and is known only to Trusted
//! contacts. The shielded one is built like Private mode's (`crate::private_builder`): no UDP
//! socket, no relay, no port mapping, only Tor; it has no IP address to give out, so nothing it
//! says (QUIC's address frames included) can carry one. Untrusted contacts' records name the
//! shielded endpoint and its own onion service ([`Shield`], put in records by
//! `RendezvousLookup::set_shield`); offers to them come from its outbox, so their tickets hold no
//! address but Tor; and the app reaches them from it, racing only Nearby and Tor
//! ([`face_for`], [`racer_for`]). Private mode shields everyone.

use iroh::EndpointId;
use iroh::address_lookup::EndpointData;

use crate::racer::RacerConfig;
use crate::record::{Record, Trust};

/// The shielded endpoint, as Untrusted contacts' records name it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shield {
    /// Its endpoint id (replaced daily like the open one's).
    pub endpoint: EndpointId,
    /// Its onion service, whose descriptor only Untrusted contacts' discovery secrets open.
    pub onion: Option<String>,
}

/// Which of the app's two endpoints deals with a contact.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Face {
    /// Every transport: Trusted contacts outside Private mode.
    Open,
    /// Tor only (and Nearby): Untrusted contacts, and everyone in Private mode.
    Shielded,
}

/// The endpoint for a contact trusted this far.
pub fn face_for(trust: Trust, private_mode: bool) -> Face {
    match (trust, private_mode) {
        (Trust::Trusted, false) => Face::Open,
        _ => Face::Shielded,
    }
}

/// The routes the racer may try for a contact trusted this far.
pub fn racer_for(trust: Trust, private_mode: bool) -> RacerConfig {
    match face_for(trust, private_mode) {
        Face::Open => RacerConfig::trusted(),
        Face::Shielded => RacerConfig::private(),
    }
}

/// What this device publishes for one contact. `open` is the open endpoint's id, `data` its
/// addresses and `onion` its onion service. In Private mode (`private`, where the endpoint is
/// already shielded) everyone gets just its id and onion address. Otherwise a Trusted contact gets
/// everything; an Untrusted one gets the shielded endpoint and its onion service, or, with no
/// shield running, only `onion` and no endpoint id (so nothing it could dial).
pub(crate) fn record_for(
    trust: Trust,
    private: bool,
    published: u64,
    open: EndpointId,
    data: &EndpointData,
    onion: Option<&str>,
    shield: Option<&Shield>,
) -> Record {
    match (private, trust, shield) {
        (true, _, _) => Record::private(published, open, onion),
        (false, Trust::Untrusted, Some(shield)) => Record::private(published, shield.endpoint, shield.onion.as_deref()),
        (false, trust, _) => Record::for_contact(trust, published, open, data, onion),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::racer::Route;

    #[test]
    fn an_untrusted_contact_is_given_the_shield_and_nothing_else() {
        let (open, shielded) = (iroh::SecretKey::from_bytes(&[1; 32]).public(), iroh::SecretKey::from_bytes(&[2; 32]).public());
        let mut data = EndpointData::new(Vec::new());
        data.add_ip_addrs(vec!["203.0.113.7:41641".parse().unwrap()]);
        data.add_relay_url("https://relay.example/".parse().unwrap());
        let shield = Shield { endpoint: shielded, onion: Some("shield.onion".into()) };

        let untrusted = record_for(Trust::Untrusted, false, 9, open, &data, Some("open.onion"), Some(&shield));
        assert_eq!(untrusted, Record::private(9, shielded, Some("shield.onion")));
        let unshielded = record_for(Trust::Untrusted, false, 9, open, &data, Some("open.onion"), None);
        assert_eq!((unshielded.endpoint, unshielded.direct.len(), unshielded.relays.len()), (None, 0, 0));

        let trusted = record_for(Trust::Trusted, false, 9, open, &data, Some("open.onion"), Some(&shield));
        assert_eq!((trusted.endpoint, trusted.direct.len(), trusted.relays.len()), (Some(open), 1, 1));
        assert_eq!(trusted.onion.as_deref(), Some("open.onion"));
        let private = record_for(Trust::Trusted, true, 9, open, &data, Some("open.onion"), Some(&shield));
        assert_eq!(private, Record::private(9, open, Some("open.onion")), "Private mode's endpoint is shielded already");
    }

    #[test]
    fn only_trusted_contacts_outside_private_mode_see_the_open_endpoint() {
        assert_eq!(face_for(Trust::Trusted, false), Face::Open);
        assert_eq!(face_for(Trust::Untrusted, false), Face::Shielded);
        assert_eq!(face_for(Trust::Trusted, true), Face::Shielded);
        assert_eq!(face_for(Trust::Untrusted, true), Face::Shielded);
        assert_eq!(face_for(Trust::default(), false), Face::Shielded, "a new contact is shielded");
    }

    #[test]
    fn untrusted_contacts_race_only_nearby_and_tor() {
        assert_eq!(racer_for(Trust::Untrusted, false).routes, [Route::Nearby, Route::Tor]);
        assert_eq!(racer_for(Trust::Trusted, true).routes, [Route::Nearby, Route::Tor]);
        assert_eq!(racer_for(Trust::Trusted, false).routes, Route::ALL);
    }
}
