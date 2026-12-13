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
use crate::record::{Record, RecordError, Trust};
use crate::rendezvous::Slot;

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

/// One contact's record sealed for `slot`, as [`crate::RendezvousLookup`] would publish it, for a
/// publisher outside the lookup: the app's webview, which already sends presence in that slot
/// every few seconds, so a second publisher there would only overwrite it (item 26). `open` is
/// the open endpoint and its addresses while it runs. With neither it nor a shield for an
/// Untrusted contact, the record says only when it was made, as a browser's does. `knock` is
/// since when this device has waited for them in your 1-on-1 (item 27).
pub fn seal_for(
    slot: &Slot,
    trust: Trust,
    published: u64,
    open: Option<(EndpointId, &EndpointData)>,
    shield: Option<&Shield>,
    knock: Option<u64>,
) -> Result<Vec<u8>, RecordError> {
    let record = match (open, trust, shield) {
        (Some((open, data)), _, _) => record_for(trust, false, published, open, data, None, shield),
        (None, Trust::Untrusted, Some(shield)) => Record::private(published, shield.endpoint, shield.onion.as_deref()),
        (None, _, _) => Record::presence(published),
    };
    seal_trimmed(slot, record.knocking(knock))
}

/// Seals `record` for `slot`; when its addresses don't fit, the last (worst) ones are dropped.
pub(crate) fn seal_trimmed(slot: &Slot, mut record: Record) -> Result<Vec<u8>, RecordError> {
    loop {
        match slot.seal(&record) {
            Err(RecordError::TooLarge) if !record.direct.is_empty() => {
                record.direct.pop();
            }
            other => return other,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::racer::Route;

    #[test]
    fn a_sealed_record_opens_for_the_contact_with_what_trust_allows() {
        let (me, them) = (iroh::SecretKey::from_bytes(&[3; 32]).public(), iroh::SecretKey::from_bytes(&[4; 32]).public());
        let (out, read) = (Slot::outgoing(&[5; 32], &me, &them, 100), Slot::incoming(&[5; 32], &them, &me, 100));
        let open = iroh::SecretKey::from_bytes(&[1; 32]).public();
        let mut data = EndpointData::new(Vec::new());
        data.add_ip_addrs(vec!["203.0.113.7:41641".parse().unwrap()]);
        let shield = Shield { endpoint: iroh::SecretKey::from_bytes(&[2; 32]).public(), onion: Some("shield.onion".into()) };

        let trusted = read.open(&seal_for(&out, Trust::Trusted, 7, Some((open, &data)), Some(&shield), None).unwrap()).unwrap();
        assert_eq!((trusted.published, trusted.endpoint, trusted.direct.len()), (7, Some(open), 1));
        let untrusted = read.open(&seal_for(&out, Trust::Untrusted, 7, Some((open, &data)), Some(&shield), None).unwrap()).unwrap();
        assert_eq!(untrusted, Record::private(7, shield.endpoint, Some("shield.onion")));
        let not_running = read.open(&seal_for(&out, Trust::Untrusted, 7, None, Some(&shield), None).unwrap()).unwrap();
        assert_eq!(not_running, untrusted, "the shield does not need the open endpoint");
        let presence = read.open(&seal_for(&out, Trust::Trusted, 7, None, None, None).unwrap()).unwrap();
        assert_eq!(presence, Record::presence(7), "only the time");
        let knocking = read.open(&seal_for(&out, Trust::Untrusted, 7, Some((open, &data)), Some(&shield), Some(6)).unwrap()).unwrap();
        assert_eq!(knocking, untrusted.knocking(Some(6)), "a knock goes with any record");
    }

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
