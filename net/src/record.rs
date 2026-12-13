//! What a rendezvous record says: how to reach this device right now.
//!
//! What goes in depends on how far this device trusts the contact ([`Record::for_contact`]):
//! a Trusted contact gets everything (endpoint id, relays, IP addresses); an Untrusted contact
//! gets only the onion address, so it can reach this device over Tor and nothing else.
//!
//! The plain record is always padded to [`PLAIN_LEN`] bytes before it is sealed, so every sealed
//! record has the same size. Whether it holds direct addresses or just an onion address cannot be
//! told from its length.

use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

use iroh::address_lookup::EndpointData;
use iroh::{PublicKey, RelayUrl};

/// Bytes of every padded plain record: 2 for the body length, then the body, then zeros.
pub(crate) const PLAIN_LEN: usize = 860;
const FORMAT: u8 = 1;
const V4: u8 = 4;
const V6: u8 = 6;

/// How far this device trusts a contact (`docs/connectivity.md`, "Trust levels decide the mode").
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash)]
pub enum Trust {
    /// Every contact starts here: it gets only Tor and Nearby, so it never learns an IP address.
    #[default]
    Untrusted,
    /// Marked Trusted by the user: every path, at full speed, which shows it this device's IP.
    Trusted,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Record {
    /// When it was made, in seconds since 1970: a newer record replaces an older one.
    pub published: u64,
    /// The iroh endpoint id the device answers on now (it changes daily). Only for Trusted
    /// contacts: with it, anyone could try the public relays and then be shown the IP address.
    pub endpoint: Option<PublicKey>,
    /// Relays it can be reached through, best first.
    pub relays: Vec<RelayUrl>,
    /// Its own IP addresses and ports, only ever for Trusted contacts.
    pub direct: Vec<SocketAddr>,
    /// Its onion service address, for Tor.
    pub onion: Option<String>,
    /// Since when (seconds since 1970) this device has been waiting for the contact in your
    /// 1-on-1, so their device can say so; `None` when it isn't (item 27). The browser reads and
    /// writes it too (`web/src/lib/rendezvous.ts`).
    pub knock: Option<u64>,
}

/// The tag before an optional knock time, after the onion address.
const KNOCK: u8 = 1;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecordError {
    /// The record does not fit the fixed size: publish fewer relays or addresses.
    TooLarge,
    /// The bytes are not a record of a format this version reads, or not sealed for this slot.
    BadRecord,
    /// The system's random number source failed.
    Random,
}

impl Record {
    /// The record this device publishes for one contact. A Trusted contact gets the endpoint id,
    /// relays and IP addresses from `data`; an Untrusted contact gets only `onion` (and the time),
    /// so nothing in its record leads to an IP address.
    pub fn for_contact(
        trust: Trust,
        published: u64,
        endpoint: PublicKey,
        data: &EndpointData,
        onion: Option<&str>,
    ) -> Self {
        let onion = onion.map(str::to_owned);
        match trust {
            Trust::Trusted => Self {
                published,
                endpoint: Some(endpoint),
                relays: data.relay_urls().cloned().collect(),
                direct: data.ip_addrs().copied().collect(),
                onion,
                knock: None,
            },
            Trust::Untrusted => Self { published, endpoint: None, relays: Vec::new(), direct: Vec::new(), onion, knock: None },
        }
    }

    /// A record that says only when it was made (and any knock), as a browser's does.
    pub fn presence(published: u64) -> Self {
        Self { published, endpoint: None, relays: Vec::new(), direct: Vec::new(), onion: None, knock: None }
    }

    /// The same record, saying this device has been waiting for the contact since `knock`.
    pub fn knocking(self, knock: Option<u64>) -> Self {
        Self { knock, ..self }
    }

    /// The record a device in Private mode publishes, for every contact whatever its trust: the
    /// endpoint id and the onion address, nothing else. The endpoint then has Tor as its only
    /// transport (`crate::private_builder`), so its id leads to no IP address.
    pub fn private(published: u64, endpoint: PublicKey, onion: Option<&str>) -> Self {
        let onion = onion.map(str::to_owned);
        Self { published, endpoint: Some(endpoint), relays: Vec::new(), direct: Vec::new(), onion, knock: None }
    }

    /// The padded plain bytes, always [`PLAIN_LEN`] long.
    pub(crate) fn encode(&self) -> Result<Vec<u8>, RecordError> {
        let mut body = vec![FORMAT];
        body.extend_from_slice(&self.published.to_be_bytes());
        put_list(&mut body, self.endpoint.as_slice(), |out, key| {
            out.extend_from_slice(key.as_bytes());
            Ok(())
        })?;
        let relays: Vec<&str> = self.relays.iter().map(|r| r.as_str()).collect();
        put_list(&mut body, &relays, |out, relay| put_text(out, relay))?;
        put_list(&mut body, &self.direct, |out, addr| {
            match addr.ip() {
                IpAddr::V4(ip) => {
                    out.push(V4);
                    out.extend_from_slice(&ip.octets());
                }
                IpAddr::V6(ip) => {
                    out.push(V6);
                    out.extend_from_slice(&ip.octets());
                }
            }
            out.extend_from_slice(&addr.port().to_be_bytes());
            Ok(())
        })?;
        put_text(&mut body, self.onion.as_deref().unwrap_or(""))?;
        if let Some(knock) = self.knock {
            body.push(KNOCK);
            body.extend_from_slice(&knock.to_be_bytes());
        }
        if body.len() > PLAIN_LEN - 2 {
            return Err(RecordError::TooLarge);
        }
        let mut plain = Vec::with_capacity(PLAIN_LEN);
        plain.extend_from_slice(&(body.len() as u16).to_be_bytes());
        plain.extend_from_slice(&body);
        plain.resize(PLAIN_LEN, 0);
        Ok(plain)
    }

    pub(crate) fn decode(plain: &[u8]) -> Result<Self, RecordError> {
        if plain.len() != PLAIN_LEN {
            return Err(RecordError::BadRecord);
        }
        let len = usize::from(u16::from_be_bytes([plain[0], plain[1]]));
        let (body, padding) = plain[2..].split_at_checked(len).ok_or(RecordError::BadRecord)?;
        if padding.iter().any(|&b| b != 0) {
            return Err(RecordError::BadRecord);
        }
        let mut r = Reader(body);
        if r.byte()? != FORMAT {
            return Err(RecordError::BadRecord);
        }
        let published = u64::from_be_bytes(r.array()?);
        let endpoint = match r.byte()? {
            0 => None,
            1 => Some(PublicKey::from_bytes(&r.array()?).map_err(|_| RecordError::BadRecord)?),
            _ => return Err(RecordError::BadRecord),
        };
        let mut relays = Vec::new();
        for _ in 0..r.byte()? {
            relays.push(r.text()?.parse().map_err(|_| RecordError::BadRecord)?);
        }
        let mut direct = Vec::new();
        for _ in 0..r.byte()? {
            let ip = match r.byte()? {
                V4 => IpAddr::V4(Ipv4Addr::from(r.array::<4>()?)),
                V6 => IpAddr::V6(Ipv6Addr::from(r.array::<16>()?)),
                _ => return Err(RecordError::BadRecord),
            };
            direct.push(SocketAddr::new(ip, u16::from_be_bytes(r.array()?)));
        }
        let onion = Some(r.text()?).filter(|o| !o.is_empty());
        let knock = match r.0.is_empty() {
            true => None,
            false if r.byte()? == KNOCK => Some(u64::from_be_bytes(r.array()?)),
            false => return Err(RecordError::BadRecord),
        };
        if !r.0.is_empty() {
            return Err(RecordError::BadRecord);
        }
        Ok(Self { published, endpoint, relays, direct, onion, knock })
    }
}

fn put_list<T>(
    out: &mut Vec<u8>,
    items: &[T],
    put: impl Fn(&mut Vec<u8>, &T) -> Result<(), RecordError>,
) -> Result<(), RecordError> {
    out.push(u8::try_from(items.len()).map_err(|_| RecordError::TooLarge)?);
    items.iter().try_for_each(|item| put(out, item))
}

fn put_text(out: &mut Vec<u8>, text: &str) -> Result<(), RecordError> {
    out.push(u8::try_from(text.len()).map_err(|_| RecordError::TooLarge)?);
    out.extend_from_slice(text.as_bytes());
    Ok(())
}

struct Reader<'a>(&'a [u8]);

impl Reader<'_> {
    fn take(&mut self, n: usize) -> Result<&[u8], RecordError> {
        let (head, rest) = self.0.split_at_checked(n).ok_or(RecordError::BadRecord)?;
        self.0 = rest;
        Ok(head)
    }
    fn byte(&mut self) -> Result<u8, RecordError> {
        Ok(self.take(1)?[0])
    }
    fn array<const N: usize>(&mut self) -> Result<[u8; N], RecordError> {
        Ok(self.take(N)?.try_into().expect("took N bytes"))
    }
    fn text(&mut self) -> Result<String, RecordError> {
        let len = usize::from(self.byte()?);
        String::from_utf8(self.take(len)?.to_vec()).map_err(|_| RecordError::BadRecord)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RELAY: &str = "https://relay.example/";

    fn sample() -> Record {
        Record {
            published: 7,
            endpoint: Some(iroh::SecretKey::from_bytes(&[3; 32]).public()),
            relays: vec![RELAY.parse().expect("url")],
            direct: vec!["192.0.2.1:9".parse().expect("v4"), "[2001:db8::1]:10".parse().expect("v6")],
            onion: None,
            knock: None,
        }
    }

    #[test]
    fn a_knock_reads_back_and_a_bad_one_is_refused() {
        let knocking = sample().knocking(Some(1_796_700_123));
        let plain = knocking.encode().expect("encode");
        assert_eq!(Record::decode(&plain), Ok(knocking.clone()));
        let presence = Record::presence(9).knocking(Some(5));
        assert_eq!(Record::decode(&presence.encode().expect("encode")), Ok(presence));
        let body = usize::from(u16::from_be_bytes([plain[0], plain[1]]));
        let tag = 2 + body - 9;
        let mut wrong_tag = plain.clone();
        wrong_tag[tag] = 2;
        let mut short = plain.clone();
        short[0..2].copy_from_slice(&((body - 1) as u16).to_be_bytes());
        short[2 + body - 1] = 0;
        for bad in [wrong_tag, short] {
            assert_eq!(Record::decode(&bad), Err(RecordError::BadRecord));
        }
    }

    #[test]
    fn round_trips_at_a_fixed_length() {
        let plain = sample().encode().expect("encode");
        assert_eq!(plain.len(), PLAIN_LEN);
        assert_eq!(Record::decode(&plain), Ok(sample()));
        let no_endpoint = Record { endpoint: None, ..sample() };
        assert_eq!(Record::decode(&no_endpoint.encode().expect("encode")), Ok(no_endpoint));
    }

    fn addresses() -> EndpointData {
        let mut data = EndpointData::new(Vec::new());
        data.add_relay_url(RELAY.parse().expect("url"));
        data.add_ip_addrs(sample().direct);
        data
    }

    #[test]
    fn contacts_start_untrusted() {
        assert_eq!(Trust::default(), Trust::Untrusted);
    }

    #[test]
    fn an_untrusted_contact_gets_only_the_onion_address() {
        let endpoint = iroh::SecretKey::from_bytes(&[3; 32]).public();
        let onion = Some("vww6ybal4bd7szmgncyruucpgfkqahzddi37ktceo3ah7ngmcopnpyyd.onion");
        let untrusted = Record::for_contact(Trust::Untrusted, 7, endpoint, &addresses(), onion);
        let expected =
            Record { published: 7, endpoint: None, relays: vec![], direct: vec![], onion: onion.map(Into::into), knock: None };
        assert_eq!(untrusted, expected);
        // Nothing in its plain bytes is an address, a port, a relay or the endpoint id.
        let plain = untrusted.encode().expect("encode");
        for bytes in [&[192, 0, 2, 1][..], &[0x20, 0x01, 0x0d, 0xb8], b"relay", endpoint.as_bytes()] {
            assert!(!plain.windows(bytes.len()).any(|w| w == bytes), "{bytes:?}");
        }
        // Without an onion service yet, it holds only the time.
        let bare = Record::for_contact(Trust::Untrusted, 7, endpoint, &addresses(), None);
        assert_eq!(bare, Record { onion: None, ..expected });
    }

    #[test]
    fn a_trusted_contact_gets_every_way_in() {
        let endpoint = iroh::SecretKey::from_bytes(&[3; 32]).public();
        let trusted = Record::for_contact(Trust::Trusted, 7, endpoint, &addresses(), None);
        assert_eq!(trusted, sample());
    }

    /// Only the contact can seal a record, but a buggy or hostile contact's bytes still must not
    /// be misread.
    #[test]
    fn refuses_malformed_plain_bytes() {
        let good = sample().encode().expect("encode");
        let body = usize::from(u16::from_be_bytes([good[0], good[1]]));
        let length = |b: &mut Vec<u8>, n: usize| b[0..2].copy_from_slice(&(n as u16).to_be_bytes());
        let endpoint_count = 2 + 1 + 8;
        let first_address = endpoint_count + 1 + 32 + 1 + 1 + RELAY.len() + 1;
        let edits: [&dyn Fn(&mut Vec<u8>); 8] = [
            &|b| b.truncate(PLAIN_LEN - 1),
            &|b| b[2 + body] = 1,           // something in the padding
            &|b| length(b, PLAIN_LEN),      // a length past the end
            &|b| length(b, body - 1),       // cut short
            &|b| length(b, body + 1),       // a trailing byte
            &|b| b[2] = 2,                  // a format this version doesn't know
            &|b| b[first_address] = 5,      // an address neither IPv4 nor IPv6
            &|b| b[endpoint_count] = 2,     // two endpoint ids
        ];
        for (i, edit) in edits.iter().enumerate() {
            let mut bad = good.clone();
            edit(&mut bad);
            assert_eq!(Record::decode(&bad), Err(RecordError::BadRecord), "case {i}");
        }
    }
}
